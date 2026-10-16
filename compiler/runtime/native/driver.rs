//! The generated executable accepts host grants and reporting options only.
//! Its checked source and compiled functions are fixed at build time.
use super::*;
use std::{
    io::{self, Write},
    path::PathBuf,
};
const USAGE: &str = "usage: native-executable [--metrics] [--explicit-io] [--allow-read ROOT] [--allow-create ROOT] [--json]\n       native-executable --virtual-io CONFIG.json [--metrics] --json";
#[derive(Default)]
struct Options {
    json: bool,
    metrics: bool,
    explicit: bool,
    read: Option<PathBuf>,
    create: Option<PathBuf>,
    virtual_io: Option<PathBuf>,
}
fn parse(args: &[String]) -> Option<Options> {
    let mut options = Options::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" if !options.json => options.json = true,
            "--metrics" if !options.metrics => options.metrics = true,
            "--explicit-io" if !options.explicit => options.explicit = true,
            "--allow-read" | "--allow-create" | "--virtual-io" => {
                let slot = match args[i].as_str() {
                    "--allow-read" => &mut options.read,
                    "--allow-create" => &mut options.create,
                    _ => &mut options.virtual_io,
                };
                i += 1;
                if slot.is_some() || i == args.len() || args[i].starts_with("--") {
                    return None;
                }
                *slot = Some(args[i].clone().into());
            }
            _ => return None,
        }
        i += 1;
    }
    if options.virtual_io.is_some()
        && (!options.json || options.explicit || options.read.is_some() || options.create.is_some())
    {
        return None;
    }
    Some(options)
}
fn write(text: &str, error: bool) -> bool {
    if error {
        writeln!(io::stderr().lock(), "{text}").is_ok()
    } else {
        writeln!(io::stdout().lock(), "{text}").is_ok()
    }
}
/// Provisional executable entry point for generated, trusted Rust code.
pub fn driver(program: &'static Program) -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        return if write(USAGE, false) { 0 } else { 1 };
    }
    let Some(options) = parse(&args) else {
        write(USAGE, true);
        return 2;
    };
    let configured = if let Some(path) = &options.virtual_io {
        crate::virtual_io::load(path)
            .map(|configuration| (configuration.host, Some(configuration.volume)))
            .map_err(|error| error.to_string())
    } else {
        (if options.explicit {
            IoHost::new_explicit(options.read.as_deref(), options.create.as_deref())
        } else {
            IoHost::new(options.read.as_deref(), options.create.as_deref())
        })
        .map(|host| (host, None))
        .map_err(|error| error.to_string())
    };
    let (mut host, volume) = match configured {
        Ok(host) => host,
        Err(error) => {
            let d = Diagnostic::new(
                "E0902",
                format!("invalid IO authority: {error}"),
                Span::new(0, 0),
            );
            let source = &program.sources[program.entry as usize];
            let (line, column) = crate::diagnostic::position(source.text, 0);
            let text = if options.json {
                serde_json::json!({"schema_version":crate::protocol::DIAGNOSTICS_SCHEMA,"path":source.path,"io":IoHost::default().report(),"diagnostics":[{"severity":"error","code":d.code,"message":d.message,"span":d.span,"line":line,"column":column,"help":d.help}]}).to_string()
            } else {
                crate::diagnostic::render(source.text, source.path, &d)
            };
            write(&text, !options.json);
            return 1;
        }
    };
    let measured = run(program, &mut host, ir::VmLimits::default());
    let failed = measured.result.is_err();
    let text = if options.json {
        let mut output = match &measured.result {
            Ok(output) => {
                serde_json::json!({"schema_version":crate::protocol::EXECUTION_SCHEMA,"output":output})
            }
            Err(error) => {
                let source = program
                    .sources
                    .iter()
                    .find(|s| s.path == error.path)
                    .map_or("", |s| s.text);
                let d = &error.diagnostic;
                let (line, column) = crate::diagnostic::position(source, d.span.start);
                serde_json::json!({"schema_version":crate::protocol::DIAGNOSTICS_SCHEMA,"path":error.path,"diagnostics":[{"severity":"error","code":d.code,"message":d.message,"span":d.span,"line":line,"column":column,"help":d.help}]})
            }
        };
        output["io"] = serde_json::to_value(host.report()).expect("IO report serialization");
        if let Some(volume) = &volume {
            output["virtual_io"] = serde_json::to_value(crate::virtual_io::snapshot(volume))
                .expect("virtual IO snapshot serialization");
        }
        output["native"] = serde_json::json!({"runtime_abi":"origin.native-runtime/2","live_slot_limit":measured.frames.live_slot_limit,"peak_slots":measured.frames.peak_slots});
        if options.metrics {
            output["metrics"] =
                serde_json::to_value(&measured.metrics).expect("metrics serialization");
        }
        output.to_string()
    } else {
        match &measured.result {
            Ok(output) => output.join("\n"),
            Err(error) => {
                let source = program
                    .sources
                    .iter()
                    .find(|s| s.path == error.path)
                    .map_or("", |s| s.text);
                crate::diagnostic::render(source, &error.path, &error.diagnostic)
            }
        }
    };
    if options.metrics && !options.json {
        write(
            &format!(
                "execution: {} steps, {} logical value-work units, {} ns",
                measured.metrics.steps, measured.metrics.value_work, measured.metrics.elapsed_ns
            ),
            true,
        );
    }
    if !write(&text, failed && !options.json) {
        return 1;
    }
    i32::from(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flags_are_explicit_and_duplicates_and_missing_roots_reject() {
        for args in [
            vec!["--json", "--json"],
            vec!["--metrics", "--metrics"],
            vec!["--explicit-io", "--explicit-io"],
            vec!["--allow-read"],
            vec!["--allow-create", "--json"],
            vec!["--allow-read", "a", "--allow-read", "b"],
            vec!["file.origin"],
            vec!["--ir-vm"],
            vec!["--virtual-io"],
            vec!["--virtual-io", "config.json"],
            vec![
                "--virtual-io",
                "config.json",
                "--json",
                "--allow-read",
                "data",
            ],
            vec![
                "--virtual-io",
                "config.json",
                "--json",
                "--allow-create",
                "data",
            ],
            vec!["--virtual-io", "config.json", "--json", "--explicit-io"],
            vec!["--virtual-io", "a", "--virtual-io", "b", "--json"],
        ] {
            assert!(parse(&args.into_iter().map(str::to_owned).collect::<Vec<_>>()).is_none());
        }
        let valid = parse(
            &[
                "--json",
                "--explicit-io",
                "--allow-read",
                "reads",
                "--allow-create",
                "writes",
                "--metrics",
            ]
            .map(str::to_owned),
        )
        .unwrap();
        assert!(valid.json && valid.metrics && valid.explicit);
        assert_eq!(valid.read.unwrap(), PathBuf::from("reads"));
        assert_eq!(valid.create.unwrap(), PathBuf::from("writes"));
        let virtual_options =
            parse(&["--virtual-io", "config.json", "--json"].map(str::to_owned)).unwrap();
        assert_eq!(
            virtual_options.virtual_io.unwrap(),
            PathBuf::from("config.json")
        );
    }
}
