use crate::Compilation;
use crate::diagnostic::{Diagnostic, Span};
use crate::lexer::is_identifier;
use crate::protocol::{RENAME_PREVIEW_SCHEMA, RENAME_SCHEMA};
use crate::semantic::SymbolKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenameRequest {
    pub schema_version: String,
    pub expected_source: String,
    pub symbol_id: String,
    pub new_name: String,
}

#[derive(Debug, Serialize)]
pub struct TextEdit {
    pub span: Span,
    pub replacement: String,
}

#[derive(Debug, Serialize)]
pub struct RenamePreview {
    pub schema_version: String,
    pub symbol_id: String,
    pub base_source: String,
    pub new_source: String,
    pub edits: Vec<TextEdit>,
    pub validation: String,
}

/// Prefix deltas let validation map thousands of references without rescanning
/// every edit. Callers supply disjoint edits sorted by their source position.
pub(crate) struct OffsetMap {
    ends: Vec<usize>,
    deltas: Vec<isize>,
}
impl OffsetMap {
    pub(crate) fn new(edits: impl IntoIterator<Item = (Span, usize)>) -> Option<Self> {
        let mut result = Self {
            ends: Vec::new(),
            deltas: Vec::new(),
        };
        let mut delta = 0isize;
        for (span, len) in edits {
            let change = isize::try_from(len)
                .ok()?
                .checked_sub(isize::try_from(span.end - span.start).ok()?)?;
            delta = delta.checked_add(change)?;
            result.ends.push(span.end);
            result.deltas.push(delta);
        }
        Some(result)
    }
    pub(crate) fn offset(&self, offset: usize) -> Option<usize> {
        let count = self.ends.partition_point(|end| *end <= offset);
        offset.checked_add_signed(if count == 0 {
            0
        } else {
            self.deltas[count - 1]
        })
    }
}

pub(crate) fn assemble<'a>(
    source: &str,
    edits: impl IntoIterator<Item = (Span, &'a str)>,
    capacity: usize,
) -> String {
    let mut output = String::with_capacity(capacity);
    let mut cursor = 0;
    for (span, replacement) in edits {
        output.push_str(&source[cursor..span.start]);
        output.push_str(replacement);
        cursor = span.end;
    }
    output.push_str(&source[cursor..]);
    output
}

/// Pure, snapshot-scoped transaction. The caller receives a preview; no file IO.
pub fn rename(
    compilation: &Compilation,
    request: &RenameRequest,
) -> Result<RenamePreview, Diagnostic> {
    let fail = |code, message| Diagnostic::new(code, message, Span::new(0, 0));
    if request.schema_version != RENAME_SCHEMA {
        return Err(fail("E0400", "unsupported rename request schema"));
    }
    if request.expected_source != compilation.source {
        return Err(fail(
            "E0401",
            "stale source snapshot; inspect the current source before requesting an edit",
        ));
    }
    let symbol = compilation
        .semantic
        .symbols
        .iter()
        .find(|s| s.id == request.symbol_id)
        .ok_or_else(|| fail("E0402", "symbol ID does not exist in this snapshot"))?;
    if matches!(symbol.kind, SymbolKind::Builtin | SymbolKind::Closure) {
        return Err(fail(
            "E0403",
            "builtin symbols and anonymous closure declarations cannot be renamed",
        ));
    }
    if !is_identifier(&request.new_name) {
        return Err(fail(
            "E0404",
            "new name must be a non-keyword ASCII identifier of at most 256 bytes",
        ));
    }
    let mut spans = vec![symbol.declaration];
    spans.extend(
        compilation
            .semantic
            .references
            .iter()
            .filter(|r| r.symbol_id == symbol.id)
            .map(|r| r.span),
    );
    spans.sort_by_key(|s| s.start);
    let offsets = OffsetMap::new(spans.iter().map(|span| (*span, request.new_name.len())))
        .ok_or_else(|| fail("E0405", "rename output size overflow"))?;
    let size = offsets
        .offset(compilation.source.len())
        .filter(|len| *len <= 1_048_576)
        .ok_or_else(|| {
            fail(
                "E0405",
                "rename would exceed prototype source limit (1 MiB)",
            )
        })?;
    let new_source = assemble(
        &compilation.source,
        spans.iter().map(|span| (*span, request.new_name.as_str())),
        size,
    );
    let updated = crate::compile_with_limits(&new_source, compilation.analysis_budget().limits)
        .map_err(|e| {
            Diagnostic::new(
                "E0405",
                format!("rename rejected by compiler: {}", e.message),
                symbol.declaration,
            )
            .help("choose a name that does not collide with another declaration")
        })?;

    // Map old declaration/reference offsets through the patch, then compare bindings.
    // Rechecking types alone would miss a type-correct name capture.
    let map_offset = |offset| {
        offsets
            .offset(offset)
            .expect("preflight checked edit offset")
    };
    let updated_ids: BTreeMap<_, _> = updated
        .semantic
        .symbols
        .iter()
        .filter(|s| s.kind != SymbolKind::Builtin)
        .map(|s| (s.declaration.start, s))
        .collect();
    let mut id_map = BTreeMap::new();
    for symbol in compilation
        .semantic
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Builtin)
    {
        id_map.insert(symbol.id.clone(), symbol.id.clone());
    }
    for old in compilation
        .semantic
        .symbols
        .iter()
        .filter(|s| s.kind != SymbolKind::Builtin)
    {
        let found = updated_ids
            .get(&map_offset(old.declaration.start))
            .ok_or_else(|| fail("E0406", "rename changed declaration structure"))?;
        if found.kind != old.kind || found.mutable != old.mutable {
            return Err(fail("E0406", "rename changed declaration structure"));
        }
        id_map.insert(old.id.clone(), found.id.clone());
    }
    if compilation.semantic.symbols.len() != updated.semantic.symbols.len()
        || !compilation
            .semantic
            .symbols
            .iter()
            .filter(|s| s.kind != SymbolKind::Builtin)
            .all(|old| {
                crate::types::mapped_symbol(
                    old,
                    updated_ids[&map_offset(old.declaration.start)],
                    &id_map,
                )
            })
        || !crate::types::mapped_records(
            &compilation.semantic.records,
            &updated.semantic.records,
            &id_map,
        )
        || !crate::types::mapped_enums(
            &compilation.semantic.enums,
            &updated.semantic.enums,
            &id_map,
        )
    {
        return Err(fail(
            "E0406",
            "rename changed declaration types or record structure",
        ));
    }
    if !crate::types::mapped_propagations(
        &compilation.semantic.propagations,
        &updated.semantic.propagations,
        &id_map,
        map_offset,
    ) {
        return Err(fail("E0406", "rename changed error propagation contracts"));
    }
    if !crate::types::mapped_closures(
        &compilation.semantic.closures,
        &updated.semantic.closures,
        &id_map,
        map_offset,
    ) {
        return Err(fail("E0406", "rename changed closure capture contracts"));
    }
    if !crate::types::mapped_resources(
        &compilation.semantic.resource_scopes,
        &updated.semantic.resource_scopes,
        &id_map,
        map_offset,
    ) {
        return Err(fail("E0406", "rename changed resource lifetime contracts"));
    }
    let updated_refs: BTreeMap<_, _> = updated
        .semantic
        .references
        .iter()
        .map(|r| (r.span.start, (r.symbol_id.as_str(), r.role.as_str())))
        .collect();
    if compilation.semantic.references.len() != updated.semantic.references.len() {
        return Err(fail("E0406", "rename changed reference structure"));
    }
    for old in &compilation.semantic.references {
        if updated_refs.get(&map_offset(old.span.start))
            != Some(&(id_map[&old.symbol_id].as_str(), old.role.as_str()))
        {
            return Err(fail("E0406", "rename would change reference bindings"));
        }
    }
    Ok(RenamePreview {
        schema_version: RENAME_PREVIEW_SCHEMA.into(),
        symbol_id: request.symbol_id.clone(),
        base_source: compilation.source.clone(),
        new_source,
        edits: spans
            .iter()
            .map(|span| TextEdit {
                span: *span,
                replacement: request.new_name.clone(),
            })
            .collect(),
        validation: "reparsed, type_checked, reference_bindings_preserved".into(),
    })
}
