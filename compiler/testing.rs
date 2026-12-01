//! Bounded project test scripts, exact frozen inputs and isolated host sessions.
//! This reversible workflow uses ordinary checked source, rather than a second
//! assertion language or permanent test-declaration/module initialization rule.
use crate::{
    diagnostic::{Diagnostic, Span, position},
    execution::Metrics,
    host_io::{IoHost, IoReport},
    ir,
    project::{self, ProjectDiagnostic},
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
mod discovery;
mod snapshot;
pub const CASE_TRACE_RESERVATION: usize = 16 * 1_048_576;
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Limits {
    pub entries: usize,
    pub tests: usize,
    pub sources: usize,
    pub source_bytes: usize,
    pub trace_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: 4096,
            tests: 128,
            sources: 512,
            source_bytes: 16 * 1_048_576,
            trace_bytes: 32 * 1_048_576,
        }
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    #[default]
    Ast,
    IrVm,
    IrReference,
}
#[derive(Debug, Default)]
pub struct Options {
    pub engine: Engine,
    pub fail_fast: bool,
    pub metrics: bool,
    pub explicit_io: bool,
    pub read_root: Option<PathBuf>,
    pub create_root: Option<PathBuf>,
}
#[derive(Debug, Serialize)]
pub struct LocatedDiagnostic {
    pub path: String,
    pub code: String,
    pub message: String,
    pub message_bytes: usize,
    pub message_truncated: bool,
    pub span: Span,
    pub line: usize,
    pub column: usize,
    pub help: Option<String>,
    pub help_bytes: usize,
    pub help_truncated: bool,
}
impl LocatedDiagnostic {
    fn new(error: ProjectDiagnostic) -> Self {
        let d = *error.diagnostic;
        let (line, column) = position(&error.source, d.span.start);
        let message_bytes = d.message.len();
        let message = prefix(&d.message, 4096).to_string();
        let help_bytes = d.help.as_ref().map_or(0, String::len);
        let help = d.help.map(|h| prefix(&h, 4096).to_string());
        let help_truncated = help.as_ref().is_some_and(|h| h.len() != help_bytes);
        Self {
            path: error.path,
            code: d.code,
            message_truncated: message.len() != message_bytes,
            message,
            message_bytes,
            span: d.span,
            line,
            column,
            help,
            help_bytes,
            help_truncated,
        }
    }
}
fn prefix(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
fn trace_size(case: &Case) -> std::io::Result<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= CASE_TRACE_RESERVATION)
                .ok_or_else(|| std::io::Error::other("trace capacity exceeded"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, case).map_err(std::io::Error::other)?;
    Ok(counter.0)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Compile,
    Lower,
    Runtime,
}
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Passed {
        output: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        metrics: Option<Metrics>,
        #[serde(skip_serializing_if = "Option::is_none")]
        vm: Option<ir::VmStats>,
        io: Box<IoReport>,
    },
    Failed {
        phase: Phase,
        diagnostic: Box<LocatedDiagnostic>,
        #[serde(skip_serializing_if = "Option::is_none")]
        metrics: Option<Metrics>,
        #[serde(skip_serializing_if = "Option::is_none")]
        vm: Option<ir::VmStats>,
        #[serde(skip_serializing_if = "Option::is_none")]
        io: Option<Box<IoReport>>,
    },
    Skipped {
        reason: SkipReason,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    FailFast,
    TraceCapacity,
}
#[derive(Debug, Serialize)]
pub struct Case {
    pub entry: String,
    pub outcome: Outcome,
}
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Failed,
    Stopped,
}
#[derive(Debug, Serialize)]
pub struct Usage {
    pub discovery_entries: usize,
    pub source_bytes: usize,
    pub trace_bytes: usize,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: String,
    pub compiler_version: String,
    pub engine: Engine,
    pub fail_fast: bool,
    pub status: Status,
    pub limits: Limits,
    pub usage: Usage,
    pub summary: Summary,
    pub sources: BTreeMap<String, String>,
    pub input_errors: BTreeMap<String, String>,
    pub cases: Vec<Case>,
}
#[derive(Debug)]
pub struct PreparedSuite {
    cases: Vec<String>,
    snapshot: snapshot::Snapshot,
    limits: Limits,
    discovery_entries: usize,
}
pub(super) fn error(path: &str, code: &str, message: impl Into<String>) -> ProjectDiagnostic {
    ProjectDiagnostic {
        path: crate::analysis::label(path),
        source: String::new(),
        diagnostic: Box::new(Diagnostic::new(code, message, Span::new(0, 0))),
    }
}
/// Freeze all reached source and read failures before executing any test.
pub fn prepare(root: impl AsRef<Path>) -> Result<PreparedSuite, ProjectDiagnostic> {
    prepare_with_limits(root, Limits::default())
}
pub fn prepare_with_limits(
    root: impl AsRef<Path>,
    limits: Limits,
) -> Result<PreparedSuite, ProjectDiagnostic> {
    prepare_scoped(root.as_ref(), limits, false)
}

pub(crate) fn prepare_workspace(root: &Path) -> Result<PreparedSuite, ProjectDiagnostic> {
    prepare_scoped(root, Limits::default(), true)
}

fn prepare_scoped(
    root: &Path,
    limits: Limits,
    workspace_only: bool,
) -> Result<PreparedSuite, ProjectDiagnostic> {
    let max = Limits::default();
    if limits.entries > max.entries
        || limits.tests > max.tests
        || limits.sources > max.sources
        || limits.source_bytes > max.source_bytes
        || limits.trace_bytes > max.trace_bytes
    {
        return Err(error(
            "<tests>",
            "E0811",
            "test limits may only lower the default bounds",
        ));
    }
    let (root, cases, discovery_entries) = discovery::discover(root, limits, workspace_only)?;
    let mut snapshot = snapshot::Snapshot::new(root, limits)?;
    for entry in &cases {
        let _ = project::compile_reader(entry, |path| snapshot.read(path));
        snapshot.check()?;
    }
    snapshot.freeze()?;
    Ok(PreparedSuite {
        cases,
        snapshot,
        limits,
        discovery_entries,
    })
}
impl PreparedSuite {
    pub fn entries(&self) -> &[String] {
        &self.cases
    }
    pub fn sources(&self) -> &BTreeMap<String, String> {
        &self.snapshot.sources
    }
    pub fn run(self, options: Options) -> Result<Report, ProjectDiagnostic> {
        let template = if options.explicit_io {
            IoHost::new_explicit(options.read_root.as_deref(), options.create_root.as_deref())
        } else {
            IoHost::new(options.read_root.as_deref(), options.create_root.as_deref())
        }
        .map_err(|e| error("<tests>", "E0902", format!("invalid IO authority: {e}")))?;
        let mut cases = Vec::with_capacity(self.cases.len());
        let mut summary = Summary {
            total: self.cases.len(),
            ..Summary::default()
        };
        let mut trace_bytes = 0;
        for entry in &self.cases {
            let skip = if options.fail_fast && summary.failed > 0 {
                Some(SkipReason::FailFast)
            } else if self.limits.trace_bytes - trace_bytes < CASE_TRACE_RESERVATION {
                Some(SkipReason::TraceCapacity)
            } else {
                None
            };
            let outcome = if let Some(reason) = skip {
                Outcome::Skipped { reason }
            } else {
                self.execute(entry, &options, &template)
            };
            let case = Case {
                entry: entry.clone(),
                outcome,
            };
            match &case.outcome {
                Outcome::Passed { .. } => summary.passed += 1,
                Outcome::Failed { .. } => summary.failed += 1,
                Outcome::Skipped { .. } => summary.skipped += 1,
            }
            if !matches!(case.outcome, Outcome::Skipped { .. }) {
                // Reservation precedes execution. The fixed runtime output/IO
                // limits and bounded diagnostic preview fit this upper bound.
                let bytes = trace_size(&case).map_err(|_| {
                    error(entry, "E0814", "test trace exceeded its reserved capacity")
                })?;
                trace_bytes += bytes;
            }
            cases.push(case);
        }
        let status = if summary.skipped > 0 {
            Status::Stopped
        } else if summary.failed > 0 {
            Status::Failed
        } else {
            Status::Passed
        };
        Ok(Report {
            schema_version: crate::protocol::TESTS_SCHEMA.into(),
            compiler_version: env!("CARGO_PKG_VERSION").into(),
            engine: options.engine,
            fail_fast: options.fail_fast,
            status,
            limits: self.limits,
            usage: Usage {
                discovery_entries: self.discovery_entries,
                source_bytes: self.snapshot.bytes,
                trace_bytes,
            },
            summary,
            sources: self.snapshot.sources,
            input_errors: self.snapshot.errors,
            cases,
        })
    }
    fn execute(&self, entry: &str, options: &Options, template: &IoHost) -> Outcome {
        let compilation = match project::compile_reader(entry, |path| self.snapshot.frozen(path)) {
            Ok(c) => c,
            Err(e) => {
                return Outcome::Failed {
                    phase: Phase::Compile,
                    diagnostic: Box::new(LocatedDiagnostic::new(e)),
                    metrics: None,
                    vm: None,
                    io: None,
                };
            }
        };
        let mut host = template.fresh_grants();
        let (result, metrics, vm) = match options.engine {
            Engine::Ast => {
                let run = compilation.run_measured_with_io(&mut host);
                (run.result, run.metrics, None)
            }
            Engine::IrVm | Engine::IrReference => {
                let ir = match compilation.lower_ir() {
                    Ok(ir) => ir,
                    Err(e) => {
                        return Outcome::Failed {
                            phase: Phase::Lower,
                            diagnostic: Box::new(LocatedDiagnostic::new(self.locate(e))),
                            metrics: None,
                            vm: None,
                            io: None,
                        };
                    }
                };
                if options.engine == Engine::IrVm {
                    let run = ir.run_measured_with_io(&mut host, ir::VmLimits::default());
                    (
                        run.result.map_err(|e| self.locate(e)),
                        run.metrics,
                        Some(run.vm),
                    )
                } else {
                    let run = ir.run_reference_measured_with_io(&mut host);
                    (run.result.map_err(|e| self.locate(e)), run.metrics, None)
                }
            }
        };
        let metrics = options.metrics.then_some(metrics);
        let io = Box::new(host.report().clone());
        match result {
            Ok(output) => Outcome::Passed {
                output,
                metrics,
                vm,
                io,
            },
            Err(e) => Outcome::Failed {
                phase: Phase::Runtime,
                diagnostic: Box::new(LocatedDiagnostic::new(e)),
                metrics,
                vm,
                io: Some(io),
            },
        }
    }
    fn locate(&self, error: ir::Error) -> ProjectDiagnostic {
        ProjectDiagnostic {
            source: self
                .snapshot
                .sources
                .get(&error.path)
                .cloned()
                .unwrap_or_default(),
            path: error.path,
            diagnostic: Box::new(error.diagnostic),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnostic_previews_preserve_utf8_and_disclose_truncation() {
        let text = "🧪".repeat(1025);
        let located = LocatedDiagnostic::new(ProjectDiagnostic {
            path: "a.origin".into(),
            source: "// 🧪\n".into(),
            diagnostic: Box::new(
                Diagnostic::new("E0300", text.clone(), Span::new(0, 0)).help(text),
            ),
        });
        assert_eq!(located.message.len(), 4096);
        assert_eq!(located.message_bytes, 4100);
        assert!(located.message_truncated && located.help_truncated);
        assert_eq!(located.help_bytes, 4100);
        assert_eq!(located.help.unwrap().len(), 4096);
    }
    #[test]
    fn fresh_test_sessions_reject_foreign_authority_and_reset_ledgers() {
        let mut template = IoHost::new_explicit(Some(Path::new(".")), None).unwrap();
        let foreign = template.read_authority().unwrap();
        let mut fresh = template.fresh_grants();
        assert!(fresh.report().authority.events.is_empty());
        assert!(fresh.report().events.is_empty());
        assert!(matches!(
            fresh.read_text_at(&foreign, "Cargo.toml"),
            Err(crate::host_io::IoError::AuthorityDenied)
        ));
        let own = fresh.read_authority().unwrap();
        assert!(
            fresh
                .read_text_at(&own, "Cargo.toml")
                .unwrap()
                .contains("origin-lang")
        );
        assert!(template.report().events.is_empty());
    }
    #[test]
    fn trace_counter_matches_actual_compact_json_without_retaining_a_copy() {
        let case = Case {
            entry: "a.test.origin".into(),
            outcome: Outcome::Passed {
                output: vec!["বাংলা 🧪\n\"\\\t".into()],
                metrics: None,
                vm: None,
                io: Box::new(IoHost::default().report().clone()),
            },
        };
        assert_eq!(
            trace_size(&case).unwrap(),
            serde_json::to_vec(&case).unwrap().len()
        );
    }
}
