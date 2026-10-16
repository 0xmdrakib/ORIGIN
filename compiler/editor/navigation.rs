use crate::{
    diagnostic::Span,
    project::{ProjectCompilation, ResolvedImport},
    semantic::{Symbol, SymbolKind},
};

pub enum Target<'a> {
    Symbol {
        path: &'a str,
        symbol: &'a Symbol,
        occurrence: Span,
    },
    Alias {
        path: &'a str,
        import: &'a ResolvedImport,
        occurrence: Span,
    },
}
fn contains(span: Span, byte: usize) -> bool {
    span.start <= byte && byte < span.end
}

/// Resolve through the compiler's checked IDs, never through text-name search.
/// Positions use half-open token ranges; punctuation/whitespace has no target.
pub fn target_at<'a>(
    project: &'a ProjectCompilation,
    path: &'a str,
    byte: usize,
) -> Option<Target<'a>> {
    let module = project.modules().get(path)?;
    for symbol in &module.semantic().symbols {
        if symbol.kind != SymbolKind::Builtin && contains(symbol.declaration, byte) {
            return Some(Target::Symbol {
                path,
                symbol,
                occurrence: symbol.declaration,
            });
        }
    }
    if let Some(reference) = module
        .semantic()
        .references
        .iter()
        .find(|r| contains(r.span, byte))
    {
        for (path, module) in project.modules() {
            if let Some(symbol) = module
                .semantic()
                .symbols
                .iter()
                .find(|s| s.id == reference.symbol_id)
            {
                return Some(Target::Symbol {
                    path,
                    symbol,
                    occurrence: reference.span,
                });
            }
        }
    }
    for import in module.imports() {
        if contains(import.alias.span, byte) {
            return Some(Target::Alias {
                path,
                import,
                occurrence: import.alias.span,
            });
        }
    }
    if let Some(reference) = module
        .module_references()
        .iter()
        .find(|r| contains(r.span, byte))
    {
        let import = module
            .imports()
            .iter()
            .find(|i| i.alias.text == reference.alias)?;
        return Some(Target::Alias {
            path,
            import,
            occurrence: reference.span,
        });
    }
    None
}

pub fn references<'a>(
    project: &'a ProjectCompilation,
    target: &Target<'a>,
    include_declaration: bool,
) -> Vec<(&'a str, Span)> {
    let mut result = Vec::new();
    match target {
        Target::Symbol { path, symbol, .. } => {
            if include_declaration && symbol.kind != SymbolKind::Builtin {
                result.push((*path, symbol.declaration));
            }
            for (path, module) in project.modules() {
                result.extend(
                    module
                        .semantic()
                        .references
                        .iter()
                        .filter(|r| r.symbol_id == symbol.id)
                        .map(|r| (path.as_str(), r.span)),
                );
            }
        }
        Target::Alias { path, import, .. } => {
            if include_declaration {
                result.push((*path, import.alias.span));
            }
            result.extend(
                project.modules()[*path]
                    .module_references()
                    .iter()
                    .filter(|r| r.alias == import.alias.text)
                    .map(|r| (*path, r.span)),
            );
        }
    }
    result.sort_by_key(|(p, s)| (*p, s.start, s.end));
    result.dedup();
    result
}
