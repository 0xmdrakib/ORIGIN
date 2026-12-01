use origin_lang::{
    diagnostic::{Diagnostic, Span},
    editor::{
        navigation::{Target, target_at},
        positions::{Encoding, LineIndex, Position},
    },
    project::{ProjectCompilation, ProjectDiagnostic},
    transaction::{self, ApplyRequest},
    workspace::MANIFEST_NAME,
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
};

const STARTER: [(&str, &str); 5] = [
    ("main.origin", include_str!("templates/main.origin")),
    ("pricing.origin", include_str!("templates/pricing.origin")),
    (
        "pricing.test.origin",
        include_str!("templates/pricing.test.origin"),
    ),
    (".gitignore", "/.origin-edit.lock\n/.origin-edit/\n"),
    (MANIFEST_NAME, include_str!("templates/origin.json")),
];

/// Reserve a new directory, then write only new files with fixed relative names.
pub fn init(root: &Path) -> io::Result<()> {
    fs::create_dir(root)?;
    let mut created = Vec::with_capacity(STARTER.len());
    for (name, content) in STARTER {
        let path = root.join(name);
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            created.push(path);
            file.write_all(content.as_bytes())
        })();
        if let Err(error) = result {
            let mut clean = true;
            for path in created.into_iter().rev() {
                clean &= fs::remove_file(path).is_ok();
            }
            clean &= fs::remove_dir(root).is_ok();
            return if clean {
                Err(error)
            } else {
                Err(io::Error::new(
                    error.kind(),
                    format!(
                        "{error}; starter directory may be incomplete, inspect it before retrying"
                    ),
                ))
            };
        }
    }
    Ok(())
}

pub fn rename_plan(
    project: &ProjectCompilation,
    module: &str,
    line: &str,
    column: &str,
    new_name: &str,
) -> Result<ApplyRequest, ProjectDiagnostic> {
    let failure = |path: &str, source: &str, message, span| ProjectDiagnostic {
        path: path.into(),
        source: source.into(),
        diagnostic: Box::new(Diagnostic::new("E0408", message, span)),
    };
    let source = &project
        .modules()
        .get(module)
        .ok_or_else(|| {
            failure(
                module,
                "",
                "expected a reachable module path relative to the entry directory",
                Span::new(0, 0),
            )
        })?
        .syntax()
        .source;
    let one_based = |value: &str| value.parse::<u32>().ok().and_then(|n| n.checked_sub(1));
    let (Some(line), Some(character)) = (one_based(line), one_based(column)) else {
        return Err(failure(
            module,
            source,
            "line and column must be positive integers",
            Span::new(0, 0),
        ));
    };
    let position = Position { line, character };
    let index = LineIndex::new(source);
    let byte = index
        .offset(position, Encoding::Utf32)
        .map_err(|error| failure(module, source, error, Span::new(0, 0)))?;
    // The LSP index clamps long columns. A CLI selection must be exact.
    if index.position(byte, Encoding::Utf32) != Ok(position) {
        return Err(failure(
            module,
            source,
            "column is outside the line",
            Span::new(byte, byte),
        ));
    }
    let Target::Symbol { symbol, .. } = target_at(project, module, byte).ok_or_else(|| {
        failure(
            module,
            source,
            "select a declaration or reference",
            Span::new(byte, byte),
        )
    })?
    else {
        return Err(failure(
            module,
            source,
            "module aliases cannot be renamed here",
            Span::new(byte, byte),
        ));
    };
    transaction::plan_rename(project, &symbol.id, new_name)
}
