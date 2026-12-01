pub mod analysis;
pub mod builtins;
pub mod component;
pub mod diagnostic;
pub mod edit;
#[cfg(feature = "native-host")]
pub mod editor;
pub mod effects;
pub mod execution;
pub mod format;
mod generics;
pub mod host_io;
pub mod ir;
pub mod native;
pub mod virtual_io;
pub mod wasm;
#[cfg(feature = "native-host")]
pub mod workspace;
/// Provisional Rust native runtime ABI. Generated checked programs only; not a
/// stable FFI or a serialized executable-document loader.
pub mod native_runtime {
    pub use crate::runtime::native::*;
}
pub mod lexer;
mod parser;
pub mod project;
pub mod protocol;
mod runtime;
pub mod semantic;
pub mod stdlib;
pub mod syntax;
#[cfg(feature = "native-host")]
pub mod testing;
#[cfg(feature = "native-host")]
pub mod transaction;
#[allow(dead_code)] // Kernel inspection APIs are also exercised by independent oracle tests.
mod type_terms;
mod types;

use diagnostic::{Diagnostic, Span};
use lexer::Token;
use semantic::SemanticModel;
use serde::Serialize;
use syntax::Program;

#[derive(Debug, Serialize)]
pub struct SyntaxSnapshot {
    pub schema_version: String,
    pub source: String,
    pub tokens: Vec<Token>,
    pub program: Program,
}

/// Best-effort tooling data. Never accepted by compile/run/rename as checked input.
#[derive(Debug, Serialize)]
pub struct RecoverySnapshot {
    pub schema_version: String,
    pub source: String,
    pub tokens: Vec<lexer::RecoveryToken>,
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
    pub diagnostics_truncated: bool,
}

impl RecoverySnapshot {
    pub fn syntax_valid(&self) -> bool {
        self.diagnostics.is_empty() && !self.diagnostics_truncated
    }
}

/// Constructed only after a successful check; all derived views share one source.
#[derive(Debug)]
pub struct Compilation {
    pub(crate) source: String,
    pub(crate) syntax: SyntaxSnapshot,
    pub(crate) semantic: SemanticModel,
    pub(crate) analysis_budget: analysis::Report,
}

impl Compilation {
    pub fn lower_ir(&self) -> Result<ir::CheckedIr, ir::Error> {
        self.lower_ir_with_limits(ir::Limits::default())
    }
    pub fn lower_ir_with_limits(&self, limits: ir::Limits) -> Result<ir::CheckedIr, ir::Error> {
        ir::standalone(self, limits)
    }
    pub fn analysis_budget(&self) -> analysis::Report {
        self.analysis_budget
    }
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn syntax(&self) -> &SyntaxSnapshot {
        &self.syntax
    }
    pub fn semantic(&self) -> &SemanticModel {
        &self.semantic
    }
    pub fn run(&self) -> Result<Vec<String>, Diagnostic> {
        runtime::execute(&self.syntax.program)
    }
    pub fn run_measured(&self) -> execution::MeasuredRun<Diagnostic> {
        runtime::execute_measured(&self.syntax.program, &mut host_io::IoHost::default())
    }
    pub fn inspect(&self) -> serde_json::Value {
        serde_json::json!({ "schema_version": protocol::INSPECTION_SCHEMA, "source": self.source, "semantic": self.semantic, "analysis_budget": self.analysis_budget })
    }
    pub fn effects(&self) -> effects::EffectReport {
        effects::standalone(self)
    }
}

pub(crate) fn check_source_size(source: &str) -> Result<(), Diagnostic> {
    if source.len() > 1_048_576 {
        return Err(Diagnostic::new(
            "E0004",
            "source exceeds prototype limit (1 MiB)",
            Span::new(0, 0),
        ));
    }
    Ok(())
}

pub fn parse(source: &str) -> Result<SyntaxSnapshot, Diagnostic> {
    parse_limited(source, analysis::TOKEN_LIMIT)
}
pub(crate) fn parse_limited(source: &str, limit: usize) -> Result<SyntaxSnapshot, Diagnostic> {
    check_source_size(source)?;
    let tokens = lexer::lex_limited(source, limit)?;
    let program = parser::parse(source, &tokens)?;
    Ok(SyntaxSnapshot {
        schema_version: protocol::SYNTAX_SCHEMA.into(),
        source: source.into(),
        tokens,
        program,
    })
}

pub fn parse_recovering(source: &str) -> Result<RecoverySnapshot, Diagnostic> {
    check_source_size(source)?;
    let mut lexical = lexer::recover(source);
    let valid_tokens: Vec<_> = lexical
        .tokens
        .iter()
        .filter_map(|token| {
            token.kind.map(|kind| Token {
                kind,
                span: token.span,
            })
        })
        .collect();
    let (program, diagnostics, truncated) =
        parser::recover(source, &valid_tokens, diagnostic::DIAGNOSTIC_LIMIT);
    lexical.diagnostics.extend(diagnostics);
    lexical.diagnostics.sort_by(|a, b| {
        (a.span.start, a.span.end, &a.code).cmp(&(b.span.start, b.span.end, &b.code))
    });
    lexical.diagnostics.dedup();
    let combined_truncated = lexical.diagnostics.len() > diagnostic::DIAGNOSTIC_LIMIT;
    lexical.diagnostics.truncate(diagnostic::DIAGNOSTIC_LIMIT);
    Ok(RecoverySnapshot {
        schema_version: protocol::RECOVERY_SCHEMA.into(),
        source: source.into(),
        tokens: lexical.tokens,
        program,
        diagnostics: lexical.diagnostics,
        diagnostics_truncated: lexical.truncated || truncated || combined_truncated,
    })
}

pub fn compile(source: &str) -> Result<Compilation, Diagnostic> {
    compile_with_limits(source, analysis::Limits::default())
}
/// Trusted hosts may raise/lower analysis work limits; source cannot change them.
pub fn compile_with_limits(
    source: &str,
    limits: analysis::Limits,
) -> Result<Compilation, Diagnostic> {
    let syntax = parse(source)?;
    let (semantic, analysis_budget) = semantic::analyze_with_limits(&syntax.program, limits)?;
    Ok(Compilation {
        source: source.into(),
        syntax,
        semantic,
        analysis_budget,
    })
}
