use origin_lang::protocol::{DIAGNOSTICS_SCHEMA, EXECUTION_SCHEMA};
use origin_lang::{
    compile,
    diagnostic::{Diagnostic, Span, position, render},
    edit::{RenameRequest, rename},
    host_io::IoHost,
    parse, parse_recovering,
    project::{self, ProjectDiagnostic, ProjectRenameRequest},
    transaction,
    workspace::Workspace,
};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

mod project_workflow;

const USAGE: &str = concat!(
    "ORIGIN experimental prototype ",
    env!("CARGO_PKG_VERSION"),
    "\nvirtual IO: origin project-run ENTRY.origin --virtual-io CONFIG.json [--metrics] [--ir-reference|--ir-vm] --json",
    "\ncomponents: origin <project-component-wasm|project-component-native|project-component-manifest> ENTRY.origin [--json]\nComponent exports are ordinary checked init/update/view functions with typed data and deny-all host effects; manifests are descriptive JSON.",
    "\nusage: origin init NEW_DIR\n       origin <run|check|ast|inspect|ir|native|wasm|effects|recover> FILE [--json]\n       origin run FILE [--metrics] [--ir-reference|--ir-vm] [--json]\n       origin fmt FILE [--check] [--json]\n       origin rename FILE REQUEST.json [--json]\n       origin <project-run|project-check|project-inspect|project-ir|project-native|project-wasm|project-effects> ENTRY.origin [--json]\n       origin project-run ENTRY.origin [--metrics] [--ir-reference|--ir-vm] [--explicit-io] [--allow-read ROOT] [--allow-create ROOT] [--json]\n       origin test ROOT [--fail-fast] [--metrics] [--ir-reference|--ir-vm] [--explicit-io] [--allow-read ROOT] [--allow-create ROOT] [--json]\n       origin project-rename ENTRY.origin REQUEST.json [--json]\n       origin project-rename-plan ENTRY.origin MODULE.origin LINE COLUMN NEW_NAME [--json]\n       origin project-apply ROOT REQUEST.json [--json]\n       origin project-edit-inspect ROOT [--json]\n       origin project-edit-recover ROOT REQUEST.json [--json]\n       origin --help | --version\nfmt writes formatted source to stdout; recover diagnoses syntax only. Project edit commands always write reviewable JSON on success. IO grants are denied by default. --explicit-io requires passed std:fs authority and disables ambient std:io operations. --metrics reports runtime execution measurements, including failed executions. --ir-reference reconstructs a runtime AST for lowering verification. --ir-vm directly evaluates typed IR operations and slots. native/project-native emit reviewable Rust source for the provisional compiled native target; use tools/build_native.py for an offline locked executable build. wasm/project-wasm emit checked Rust source for the provisional one-shot Wasm guest; use tools/build_wasm.py to build the module offline.",
    "\nFrom an ORIGIN project directory: origin <check|run|inspect|test> [--json]\n",
    "       origin rename-plan MODULE.origin LINE COLUMN NEW_NAME [--json]",
);

#[derive(Default)]
struct Grants {
    read: Option<PathBuf>,
    create: Option<PathBuf>,
    virtual_io: Option<PathBuf>,
    explicit: bool,
    metrics: bool,
    ir_reference: bool,
    ir_vm: bool,
    fail_fast: bool,
}
fn main_tests(
    prepared: Result<origin_lang::testing::PreparedSuite, ProjectDiagnostic>,
    machine: bool,
    grants: &Grants,
) -> ExitCode {
    use origin_lang::testing::{self, Engine, Outcome, Status};
    let options = testing::Options {
        engine: if grants.ir_vm {
            Engine::IrVm
        } else if grants.ir_reference {
            Engine::IrReference
        } else {
            Engine::Ast
        },
        fail_fast: grants.fail_fast,
        metrics: grants.metrics,
        explicit_io: grants.explicit,
        read_root: grants.read.clone(),
        create_root: grants.create.clone(),
    };
    match prepared.and_then(|suite| suite.run(options)) {
        Ok(report) => {
            let code = if report.status == Status::Passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            };
            let text = if machine {
                json(&report).expect("test report serialization")
            } else {
                let mut lines = Vec::new();
                for case in &report.cases {
                    match &case.outcome {
                        Outcome::Passed { .. } => lines.push(format!("PASS {}", case.entry)),
                        Outcome::Skipped { reason } => {
                            lines.push(format!("SKIP {} ({reason:?})", case.entry))
                        }
                        Outcome::Failed {
                            phase,
                            diagnostic: d,
                            ..
                        } => {
                            lines.push(format!("FAIL {} ({phase:?})", case.entry));
                            let source = report.sources.get(&d.path).map_or("", String::as_str);
                            lines.push(render(
                                source,
                                &d.path,
                                &Diagnostic {
                                    code: d.code.clone(),
                                    message: d.message.clone(),
                                    span: d.span,
                                    help: d.help.clone(),
                                },
                            ));
                        }
                    }
                }
                lines.push(format!(
                    "tests: {} passed; {} failed; {} skipped; {} total",
                    report.summary.passed,
                    report.summary.failed,
                    report.summary.skipped,
                    report.summary.total
                ));
                lines.join("\n")
            };
            emit(&text, false, code)
        }
        Err(error) => {
            let d = *error.diagnostic;
            let (line, column) = position(&error.source, d.span.start);
            let text = if machine {
                serde_json::json!({"schema_version":DIAGNOSTICS_SCHEMA,"path":error.path,"diagnostics":[{"severity":"error","code":d.code,"message":d.message,"span":d.span,"line":line,"column":column,"help":d.help}]}).to_string()
            } else {
                render(&error.source, &error.path, &d)
            };
            emit(&text, !machine, ExitCode::from(1))
        }
    }
}

fn read_text(path: &str, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "input exceeds prototype size limit",
        ));
    }
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[derive(Default)]
struct ProjectObservations {
    volume: Option<origin_lang::host_io::MemoryVolume>,
    metrics: Option<origin_lang::execution::Metrics>,
    vm: Option<origin_lang::ir::VmStats>,
}

fn project_dispatch(
    args: &[String],
    machine: bool,
    grants: &Grants,
    workspace: Option<&Workspace>,
    host: &mut IoHost,
    observations: &mut ProjectObservations,
) -> Result<String, ProjectDiagnostic> {
    if matches!(
        args[0].as_str(),
        "project-apply" | "project-edit-inspect" | "project-edit-recover"
    ) {
        return transaction_dispatch(args);
    }
    let compilation = match workspace {
        Some(workspace) => workspace.compile(),
        None => project::load(&args[1]),
    }?;
    let ProjectObservations {
        volume,
        metrics,
        vm,
    } = observations;
    let wrap = |diagnostic| ProjectDiagnostic {
        path: compilation.entry().into(),
        source: compilation.sources()[compilation.entry()].clone(),
        diagnostic: Box::new(diagnostic),
    };
    match args[0].as_str() {
        "project-inspect" => json(&compilation.inspect()).map_err(wrap),
        "project-effects" => json(&compilation.effects()).map_err(wrap),
        "project-component-wasm" | "project-component-native" | "project-component-manifest" => {
            let component_error = |e: origin_lang::ir::Error| ProjectDiagnostic {
                source: compilation
                    .sources()
                    .get(&e.path)
                    .cloned()
                    .unwrap_or_default(),
                path: e.path,
                diagnostic: Box::new(e.diagnostic),
            };
            let checked = compilation.component_exports().map_err(component_error)?;
            if args[0] == "project-component-manifest" {
                json(checked.manifest()).map_err(wrap)
            } else {
                let artifact = if args[0] == "project-component-native" {
                    checked.emit_native()
                } else {
                    checked.emit_wasm()
                }
                .map_err(component_error)?;
                if machine {
                    json(&artifact).map_err(wrap)
                } else {
                    Ok(artifact.rust_source)
                }
            }
        }
        "project-ir" | "project-native" | "project-wasm" => {
            let ir = compilation.lower_ir().map_err(|e| ProjectDiagnostic {
                source: compilation
                    .modules()
                    .get(&e.path)
                    .map_or(String::new(), |m| m.syntax().source.clone()),
                path: e.path,
                diagnostic: Box::new(e.diagnostic),
            })?;
            if args[0] == "project-native" {
                let artifact = ir.emit_native().map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .sources()
                        .get(&e.path)
                        .cloned()
                        .unwrap_or_default(),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?;
                if machine {
                    json(&artifact).map_err(wrap)
                } else {
                    Ok(artifact.rust_source)
                }
            } else if args[0] == "project-wasm" {
                let artifact = ir.emit_wasm().map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .sources()
                        .get(&e.path)
                        .cloned()
                        .unwrap_or_default(),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?;
                if machine {
                    json(&artifact).map_err(wrap)
                } else {
                    Ok(artifact.rust_source)
                }
            } else {
                json(ir.document()).map_err(wrap)
            }
        }
        "project-check" => {
            if machine {
                json(&serde_json::json!({"schema_version":DIAGNOSTICS_SCHEMA,"diagnostics":[]}))
                    .map_err(wrap)
            } else {
                Ok("project check passed".into())
            }
        }
        "project-run" => {
            let configured = if let Some(path) = &grants.virtual_io {
                origin_lang::virtual_io::load(path)
                    .map(|configuration| (configuration.host, Some(configuration.volume)))
                    .map_err(|error| error.to_string())
            } else {
                (if grants.explicit {
                    IoHost::new_explicit(grants.read.as_deref(), grants.create.as_deref())
                } else {
                    IoHost::new(grants.read.as_deref(), grants.create.as_deref())
                })
                .map(|host| (host, None))
                .map_err(|error| error.to_string())
            }
            .map_err(|e| {
                wrap(Diagnostic::new(
                    "E0902",
                    format!("invalid IO authority: {e}"),
                    Span::new(0, 0),
                ))
            })?;
            *host = configured.0;
            *volume = configured.1;
            let output = if grants.ir_vm {
                let ir = compilation.lower_ir().map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .modules()
                        .get(&e.path)
                        .map_or(String::new(), |m| m.syntax().source.clone()),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?;
                let measured = ir.run_measured_with_io(host, origin_lang::ir::VmLimits::default());
                *vm = Some(measured.vm);
                if grants.metrics {
                    *metrics = Some(measured.metrics);
                }
                measured.result.map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .modules()
                        .get(&e.path)
                        .map_or(String::new(), |m| m.syntax().source.clone()),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?
            } else if grants.ir_reference {
                let ir = compilation.lower_ir().map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .modules()
                        .get(&e.path)
                        .map_or(String::new(), |m| m.syntax().source.clone()),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?;
                let measured = ir.run_reference_measured_with_io(host);
                if grants.metrics {
                    *metrics = Some(measured.metrics);
                }
                measured.result.map_err(|e| ProjectDiagnostic {
                    source: compilation
                        .modules()
                        .get(&e.path)
                        .map_or(String::new(), |m| m.syntax().source.clone()),
                    path: e.path,
                    diagnostic: Box::new(e.diagnostic),
                })?
            } else if grants.metrics {
                let measured = compilation.run_measured_with_io(host);
                *metrics = Some(measured.metrics);
                measured.result?
            } else {
                compilation.run_with_io(host)?
            };
            if machine {
                let mut value = serde_json::json!({"schema_version":EXECUTION_SCHEMA,"output":output,"io":host.report()});
                if let Some(volume) = volume {
                    value["virtual_io"] =
                        serde_json::to_value(origin_lang::virtual_io::snapshot(volume))
                            .expect("virtual IO snapshot serialization");
                }
                if let Some(info) = vm {
                    value["vm"] = serde_json::to_value(info).expect("VM stats serialization");
                }
                if let Some(metrics) = metrics {
                    value["metrics"] =
                        serde_json::to_value(metrics).expect("metrics serialization");
                }
                json(&value).map_err(wrap)
            } else {
                Ok(output.join("\n"))
            }
        }
        "project-rename-plan" => {
            let plan = project_workflow::rename_plan(
                &compilation,
                &args[2],
                &args[3],
                &args[4],
                &args[5],
            )?;
            json(&plan).map_err(wrap)
        }
        "project-rename" => {
            let text = read_text(&args[2], 32 * 1_048_576).map_err(|e| {
                wrap(Diagnostic::new(
                    "E0900",
                    format!("cannot read project rename request: {e}"),
                    Span::new(0, 0),
                ))
            })?;
            let request: ProjectRenameRequest = serde_json::from_str(&text).map_err(|e| {
                wrap(Diagnostic::new(
                    "E0407",
                    format!("invalid project rename request: {e}"),
                    Span::new(0, 0),
                ))
            })?;
            json(&project::rename(&compilation, &request)?).map_err(wrap)
        }
        _ => unreachable!("validated project command"),
    }
}

// These commands deliberately run before ordinary source loading: an interrupted
// edit must remain inspectable and recoverable while source readers are blocked.
fn transaction_dispatch(args: &[String]) -> Result<String, ProjectDiagnostic> {
    let wrap = |diagnostic| ProjectDiagnostic {
        path: args[1].clone(),
        source: String::new(),
        diagnostic: Box::new(diagnostic),
    };
    let request = |description: &str| {
        read_text(&args[2], transaction::REQUEST_BYTES as u64).map_err(|e| {
            wrap(Diagnostic::new(
                "E0900",
                format!("cannot read {description}: {e}"),
                Span::new(0, 0),
            ))
        })
    };
    match args[0].as_str() {
        "project-apply" => {
            let text = request("project apply request")?;
            let request: transaction::ApplyRequest = serde_json::from_str(&text).map_err(|e| {
                wrap(Diagnostic::new(
                    "E0407",
                    format!("invalid project apply request: {e}"),
                    Span::new(0, 0),
                ))
            })?;
            json(&transaction::apply(&args[1], &request)?).map_err(wrap)
        }
        "project-edit-inspect" => json(&transaction::inspect(&args[1])?).map_err(wrap),
        "project-edit-recover" => {
            let text = request("project edit recovery request")?;
            let request: transaction::RecoveryRequest =
                serde_json::from_str(&text).map_err(|e| {
                    wrap(Diagnostic::new(
                        "E0407",
                        format!("invalid project edit recovery request: {e}"),
                        Span::new(0, 0),
                    ))
                })?;
            let result = transaction::recover(&args[1], &request)?;
            json(&serde_json::json!({
                "schema_version": origin_lang::protocol::RECOVERY_RESULT_SCHEMA,
                "result": result,
            }))
            .map_err(wrap)
        }
        _ => unreachable!("validated transaction command"),
    }
}

fn main_project(
    args: &[String],
    machine: bool,
    grants: &Grants,
    workspace: Option<&Workspace>,
) -> ExitCode {
    let mut host = IoHost::default();
    let mut observations = ProjectObservations::default();
    let (text, stderr, code) = match project_dispatch(
        args,
        machine,
        grants,
        workspace,
        &mut host,
        &mut observations,
    ) {
        Ok(text) => (text, false, ExitCode::SUCCESS),
        Err(error) => {
            let diagnostic = &error.diagnostic;
            let text = if machine {
                let mut value = project_diagnostics(&error);
                if args[0] == "project-run" {
                    value["io"] =
                        serde_json::to_value(host.report()).expect("IO report serialization");
                }
                if let Some(volume) = &observations.volume {
                    value["virtual_io"] =
                        serde_json::to_value(origin_lang::virtual_io::snapshot(volume))
                            .expect("virtual IO snapshot serialization");
                }
                if let Some(info) = &observations.vm {
                    value["vm"] = serde_json::to_value(info).expect("VM stats serialization");
                }
                if let Some(metrics) = &observations.metrics {
                    value["metrics"] =
                        serde_json::to_value(metrics).expect("metrics serialization");
                }
                value.to_string()
            } else {
                render(&error.source, &error.path, diagnostic)
            };
            (text, !machine, ExitCode::from(1))
        }
    };
    if !machine {
        emit_metrics(observations.metrics.as_ref());
        for event in host.report().events.iter().filter(|event| event.created) {
            let _ = write_output(
                &format!(
                    "I/O created {:?}: {} bytes; {:?}",
                    event.path, event.transferred_bytes, event.outcome
                ),
                true,
            );
        }
    }
    emit(&text, stderr, code)
}

fn project_diagnostics(error: &ProjectDiagnostic) -> serde_json::Value {
    let diagnostic = &error.diagnostic;
    let (line, column) = position(&error.source, diagnostic.span.start);
    serde_json::json!({
        "schema_version": DIAGNOSTICS_SCHEMA,
        "path": error.path,
        "diagnostics": [{
            "severity": "error", "code": diagnostic.code, "message": diagnostic.message,
            "span": diagnostic.span, "line": line, "column": column, "help": diagnostic.help,
        }],
    })
}

fn main_workspace(mut args: Vec<String>, machine: bool, grants: &Grants) -> ExitCode {
    let workspace = env::current_dir()
        .map_err(|error| ProjectDiagnostic {
            path: ".".into(),
            source: String::new(),
            diagnostic: Box::new(Diagnostic::new(
                "E0900",
                format!("cannot read the working directory: {error}"),
                Span::new(0, 0),
            )),
        })
        .and_then(|start| Workspace::discover(&start));
    let workspace = match workspace {
        Ok(workspace) => workspace,
        Err(error) => {
            let exit = if error.diagnostic.code == "E0510" {
                2
            } else {
                1
            };
            let text = if machine {
                project_diagnostics(&error).to_string()
            } else {
                render(&error.source, &error.path, &error.diagnostic)
            };
            return emit(&text, !machine, ExitCode::from(exit));
        }
    };
    if args[0] == "test" {
        return main_tests(workspace.prepare_tests(), machine, grants);
    }
    args[0] = format!("project-{}", args[0]);
    args.insert(1, workspace.entry().into());
    main_project(&args, machine, grants, Some(&workspace))
}

fn emit_metrics(metrics: Option<&origin_lang::execution::Metrics>) {
    if let Some(metrics) = metrics {
        let _ = write_output(
            &format!(
                "execution: {} steps, {} logical value-work units, {} ns",
                metrics.steps, metrics.value_work, metrics.elapsed_ns
            ),
            true,
        );
    }
}

fn emit(text: &str, stderr: bool, code: ExitCode) -> ExitCode {
    if text.is_empty() {
        return code;
    }
    match write_output(text, stderr) {
        Ok(()) => code,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => code,
        Err(e) => {
            let _ = write_output(&format!("output failed: {e}"), true);
            ExitCode::from(1)
        }
    }
}

fn write_output(text: &str, stderr: bool) -> io::Result<()> {
    if stderr {
        writeln!(io::stderr().lock(), "{text}")
    } else {
        writeln!(io::stdout().lock(), "{text}")
    }
}

fn json(value: &impl serde::Serialize) -> Result<String, Diagnostic> {
    serde_json::to_string_pretty(value).map_err(|e| {
        Diagnostic::new(
            "E0901",
            format!("serialization failed: {e}"),
            Span::new(0, 0),
        )
    })
}

fn dispatch(
    command: &str,
    source: &str,
    request_path: Option<&str>,
    machine: bool,
    options: &Grants,
    metrics: &mut Option<origin_lang::execution::Metrics>,
    vm: &mut Option<origin_lang::ir::VmStats>,
) -> Result<String, Diagnostic> {
    let measured = options.metrics;
    let ir_reference = options.ir_reference;
    match command {
        "ast" => json(&parse(source)?),
        "recover" => json(&parse_recovering(source)?),
        "fmt" => {
            let preview = origin_lang::format::format(source)?;
            if request_path == Some("--check") && preview.changed {
                return Err(
                    Diagnostic::new("E0601", "source needs formatting", Span::new(0, 0)).help(
                        "run origin fmt FILE to review the formatted source; no file is changed",
                    ),
                );
            }
            if machine {
                json(&preview)
            } else if request_path == Some("--check") {
                Ok("format check passed".into())
            } else {
                // write_output supplies exactly one final newline.
                Ok(preview
                    .formatted_source
                    .strip_suffix('\n')
                    .unwrap_or(&preview.formatted_source)
                    .into())
            }
        }
        "inspect" => json(&compile(source)?.inspect()),
        "ir" => {
            let ir = compile(source)?.lower_ir().map_err(|e| e.diagnostic)?;
            json(ir.document())
        }
        "native" => {
            let ir = compile(source)?.lower_ir().map_err(|e| e.diagnostic)?;
            let artifact = ir.emit_native().map_err(|e| e.diagnostic)?;
            if machine {
                json(&artifact)
            } else {
                Ok(artifact.rust_source)
            }
        }
        "wasm" => {
            let ir = compile(source)?.lower_ir().map_err(|e| e.diagnostic)?;
            let artifact = ir.emit_wasm().map_err(|e| e.diagnostic)?;
            if machine {
                json(&artifact)
            } else {
                Ok(artifact.rust_source)
            }
        }
        "effects" => json(&compile(source)?.effects()),
        "check" => {
            compile(source)?;
            if machine {
                json(&serde_json::json!({"schema_version":DIAGNOSTICS_SCHEMA, "diagnostics":[]}))
            } else {
                Ok("check passed".into())
            }
        }
        "run" => {
            let compilation = compile(source)?;
            let output = if options.ir_vm {
                let ir = compilation.lower_ir().map_err(|e| e.diagnostic)?;
                let run = ir.run_measured_with_io(
                    &mut IoHost::default(),
                    origin_lang::ir::VmLimits::default(),
                );
                *vm = Some(run.vm);
                if measured {
                    *metrics = Some(run.metrics);
                }
                run.result.map_err(|e| e.diagnostic)?
            } else if ir_reference {
                let ir = compilation.lower_ir().map_err(|e| e.diagnostic)?;
                let run = ir.run_reference_measured_with_io(&mut IoHost::default());
                if measured {
                    *metrics = Some(run.metrics);
                }
                run.result.map_err(|e| e.diagnostic)?
            } else if measured {
                let measured = compilation.run_measured();
                *metrics = Some(measured.metrics);
                measured.result?
            } else {
                compilation.run()?
            };
            if machine {
                let mut value =
                    serde_json::json!({"schema_version":EXECUTION_SCHEMA, "output":output});
                if let Some(info) = vm {
                    value["vm"] = serde_json::to_value(info).expect("VM stats serialization");
                }
                if let Some(metrics) = metrics {
                    value["metrics"] =
                        serde_json::to_value(metrics).expect("metrics serialization");
                }
                json(&value)
            } else {
                Ok(output.join("\n"))
            }
        }
        "rename" => {
            let path = request_path.expect("validated arguments");
            let text = read_text(path, 8 * 1_048_576).map_err(|e| {
                Diagnostic::new(
                    "E0900",
                    format!("cannot read rename request: {e}"),
                    Span::new(0, 0),
                )
            })?;
            let request: RenameRequest = serde_json::from_str(&text).map_err(|e| {
                Diagnostic::new(
                    "E0407",
                    format!("invalid rename request: {e}"),
                    Span::new(0, 0),
                )
            })?;
            json(&rename(&compile(source)?, &request)?)
        }
        _ => unreachable!("validated command"),
    }
}

fn main() -> ExitCode {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args == ["--version"] {
        let _ = write_output(
            concat!("ORIGIN ", env!("CARGO_PKG_VERSION"), " (experimental)"),
            false,
        );
        return ExitCode::SUCCESS;
    }
    if args == ["--help"] || args == ["-h"] {
        let _ = write_output(USAGE, false);
        return ExitCode::SUCCESS;
    }
    let machine = args.last().is_some_and(|s| s == "--json");
    if machine {
        args.pop();
    }
    let workspace_mode = match args.first().map(String::as_str) {
        Some("rename-plan") => true,
        Some("check" | "run" | "inspect" | "test") => {
            args.get(1).is_none_or(|arg| arg.starts_with("--"))
        }
        _ => false,
    };
    let flags_start = if workspace_mode { 1 } else { 2 };
    let mut grants = Grants::default();
    if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "run" | "project-run" | "test"))
        && args.len() > flags_start
    {
        let flags = args.split_off(flags_start);
        let mut valid = true;
        let mut index = 0;
        while index < flags.len() {
            if flags[index] == "--fail-fast" && args[0] == "test" {
                if grants.fail_fast {
                    valid = false;
                    break;
                }
                grants.fail_fast = true;
                index += 1;
                continue;
            }
            if flags[index] == "--metrics" {
                if grants.metrics {
                    valid = false;
                    break;
                }
                grants.metrics = true;
                index += 1;
                continue;
            }
            if flags[index] == "--ir-vm" {
                if grants.ir_vm || grants.ir_reference {
                    valid = false;
                    break;
                }
                grants.ir_vm = true;
                index += 1;
                continue;
            }
            if flags[index] == "--ir-reference" {
                if grants.ir_reference || grants.ir_vm {
                    valid = false;
                    break;
                }
                grants.ir_reference = true;
                index += 1;
                continue;
            }
            if args[0] == "run" && !workspace_mode {
                valid = false;
                break;
            }
            if flags[index] == "--virtual-io"
                && (args[0] == "project-run" || (workspace_mode && args[0] == "run"))
            {
                if grants.virtual_io.is_some()
                    || index + 1 >= flags.len()
                    || flags[index + 1].starts_with("--")
                {
                    valid = false;
                    break;
                }
                grants.virtual_io = Some(PathBuf::from(&flags[index + 1]));
                index += 2;
                continue;
            }
            if flags[index] == "--explicit-io" {
                if grants.explicit {
                    valid = false;
                    break;
                }
                grants.explicit = true;
                index += 1;
                continue;
            }
            let slot = match flags[index].as_str() {
                "--allow-read" => &mut grants.read,
                "--allow-create" => &mut grants.create,
                _ => {
                    valid = false;
                    break;
                }
            };
            if slot.is_some() || index + 1 >= flags.len() || flags[index + 1].starts_with("--") {
                valid = false;
                break;
            }
            *slot = Some(PathBuf::from(&flags[index + 1]));
            index += 2;
        }
        if grants.virtual_io.is_some()
            && (!machine || grants.explicit || grants.read.is_some() || grants.create.is_some())
        {
            valid = false;
        }
        if !valid {
            let _ = write_output(USAGE, true);
            return ExitCode::from(2);
        }
    }
    let valid = match args.first().map(String::as_str) {
        Some("rename-plan") => args.len() == 5,
        Some("check" | "run" | "inspect" | "test") if workspace_mode => args.len() == 1,
        Some(
            "run"
            | "test"
            | "check"
            | "ast"
            | "inspect"
            | "ir"
            | "native"
            | "wasm"
            | "effects"
            | "recover"
            | "project-run"
            | "project-check"
            | "project-inspect"
            | "project-ir"
            | "project-native"
            | "project-wasm"
            | "project-component-wasm"
            | "project-component-native"
            | "project-component-manifest"
            | "project-effects"
            | "project-edit-inspect",
        ) => args.len() == 2,
        Some("init") => args.len() == 2 && !machine,
        Some("project-rename-plan") => args.len() == 6,
        Some("fmt") => args.len() == 2 || (args.len() == 3 && args[2] == "--check"),
        Some("rename" | "project-rename" | "project-apply" | "project-edit-recover") => {
            args.len() == 3
        }
        _ => false,
    };
    if !valid {
        let _ = write_output(USAGE, true);
        return ExitCode::from(2);
    }
    if workspace_mode {
        return main_workspace(args, machine, &grants);
    }
    if args[0] == "init" {
        return match project_workflow::init(PathBuf::from(&args[1]).as_path()) {
            Ok(()) => emit(
                &format!(
                    "Created {} with origin.json, a runnable example and tests.\nEnter that directory and run origin check, origin run or origin test.",
                    args[1],
                ),
                false,
                ExitCode::SUCCESS,
            ),
            Err(error) => emit(
                &format!("cannot initialize new project at {:?}: {error}", args[1]),
                true,
                ExitCode::from(1),
            ),
        };
    }
    if args[0].starts_with("project-") {
        return main_project(&args, machine, &grants, None);
    }
    if args[0] == "test" {
        return main_tests(
            origin_lang::testing::prepare(Path::new(&args[1])),
            machine,
            &grants,
        );
    }
    let path = &args[1];
    let source = origin_lang::transaction::read_source(path);
    if args[0] == "recover"
        && let Ok(source) = &source
        && let Ok(snapshot) = parse_recovering(source)
    {
        let valid = snapshot.syntax_valid();
        let text = if machine {
            serde_json::to_string_pretty(&snapshot).expect("recovery serialization")
        } else if valid {
            "syntax check passed (semantic checking not requested)".into()
        } else {
            let mut text = snapshot
                .diagnostics
                .iter()
                .map(|d| render(source, path, d))
                .collect::<Vec<_>>()
                .join("\n\n");
            if snapshot.diagnostics_truncated {
                text.push_str(
                    "\nrecovery limit reached; further regions may not have been analyzed",
                );
            }
            text
        };
        let code = if valid {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
        return emit(&text, !machine && !valid, code);
    }
    let mut metrics = None;
    let mut vm = None;
    let result = match &source {
        Ok(source) => dispatch(
            &args[0],
            source,
            args.get(2).map(String::as_str),
            machine,
            &grants,
            &mut metrics,
            &mut vm,
        ),
        Err(e) => Err(e.clone()),
    };
    let text_source = source.as_deref().unwrap_or("");
    let (text, stderr, code) = match result {
        Ok(text) => (text, false, ExitCode::SUCCESS),
        Err(error) => {
            let (line, column) = position(text_source, error.span.start);
            let text = if machine {
                let mut value = serde_json::json!({"schema_version":DIAGNOSTICS_SCHEMA, "path":path, "diagnostics":[{"severity":"error", "code":error.code, "message":error.message, "span":error.span, "line":line, "column":column, "help":error.help}]});
                if let Some(info) = &vm {
                    value["vm"] = serde_json::to_value(info).expect("VM stats serialization");
                }
                if let Some(metrics) = &metrics {
                    value["metrics"] =
                        serde_json::to_value(metrics).expect("metrics serialization");
                }
                value.to_string()
            } else {
                render(text_source, path, &error)
            };
            (text, !machine, ExitCode::from(1))
        }
    };
    if !machine {
        emit_metrics(metrics.as_ref());
    }
    emit(&text, stderr, code)
}
