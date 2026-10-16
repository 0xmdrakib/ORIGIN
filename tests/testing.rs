use origin_lang::testing::{self, Engine, Limits, Options, Outcome, SkipReason, Status};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Tree(PathBuf);
impl Tree {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "origin-suite-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn file(&self, name: &str, source: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        let path = fs::canonicalize(&self.0).unwrap();
        let root = fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(
            path.starts_with(&root)
                && path != root
                && path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("origin-suite-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
fn comparable(report: testing::Report) -> serde_json::Value {
    let mut r = serde_json::to_value(report).unwrap();
    r.as_object_mut().unwrap().remove("engine");
    r["usage"].as_object_mut().unwrap().remove("trace_bytes");
    for case in r["cases"].as_array_mut().unwrap() {
        let out = case["outcome"].as_object_mut().unwrap();
        out.remove("vm");
        if let Some(m) = out.get_mut("metrics") {
            m.as_object_mut().unwrap().remove("elapsed_ns");
        }
    }
    r
}
#[test]
fn root_relative_nested_tests_and_engines_agree() {
    let root = Path::new("examples/testing");
    let mut expected = None;
    for engine in [Engine::Ast, Engine::IrVm, Engine::IrReference] {
        let suite = testing::prepare(root).unwrap();
        assert_eq!(
            suite.entries(),
            ["basic.test.origin", "nested/collections.test.origin"]
        );
        let report = suite
            .run(Options {
                engine,
                metrics: true,
                ..Options::default()
            })
            .unwrap();
        assert_eq!(report.status, Status::Passed);
        assert_eq!(report.summary.passed, 2);
        let value = comparable(report);
        if let Some(before) = &expected {
            assert_eq!(before, &value);
        }
        expected = Some(value);
    }
}
#[test]
fn snapshot_freezes_successful_and_missing_sources_before_execution() {
    let root = Tree::new();
    root.file(
        "a.test.origin",
        "import \"lib.origin\" as lib;assert(lib.n()==7);",
    );
    root.file("lib.origin", "fn n()->Int{return 7;}");
    root.file(
        "b.test.origin",
        "import \"missing.origin\" as lib;print(lib.n());",
    );
    let suite = testing::prepare(&root.0).unwrap();
    root.file("lib.origin", "fn n()->Int{return 99;}");
    root.file("missing.origin", "fn n()->Int{return 42;}");
    let report = suite.run(Options::default()).unwrap();
    assert_eq!(report.summary.passed, 1);
    assert_eq!(report.summary.failed, 1);
    assert_eq!(report.sources["lib.origin"], "fn n()->Int{return 7;}");
    assert!(report.input_errors.contains_key("missing.origin"));
    assert!(matches!(
        report.cases[1].outcome,
        Outcome::Failed {
            phase: testing::Phase::Compile,
            ..
        }
    ));
}
#[test]
fn compile_trap_fuel_and_failure_order_are_not_masked() {
    let root = Tree::new();
    root.file("c.test.origin", "while true{}");
    root.file("a.test.origin", "let n:Int=true;");
    root.file("d.test.origin", "assert(true);");
    root.file("b.test.origin", "// 🧪 বাংলা\nassert(false);");
    for engine in [Engine::Ast, Engine::IrVm, Engine::IrReference] {
        let report = testing::prepare(&root.0)
            .unwrap()
            .run(Options {
                engine,
                metrics: true,
                ..Options::default()
            })
            .unwrap();
        assert_eq!(report.status, Status::Failed);
        assert_eq!(report.summary.failed, 3);
        assert_eq!(report.summary.passed, 1);
        if let Outcome::Failed {
            diagnostic,
            metrics,
            ..
        } = &report.cases[1].outcome
        {
            assert_eq!(diagnostic.line, 2);
            assert!(metrics.is_some());
        } else {
            panic!("expected runtime failure");
        }
    }
    let report = testing::prepare(&root.0)
        .unwrap()
        .run(Options {
            fail_fast: true,
            ..Options::default()
        })
        .unwrap();
    assert_eq!(report.status, Status::Stopped);
    assert_eq!(report.summary.failed, 1);
    assert_eq!(report.summary.skipped, 3);
    assert!(matches!(
        report.cases[1].outcome,
        Outcome::Skipped {
            reason: SkipReason::FailFast
        }
    ));
}
#[test]
fn discovery_and_snapshot_capacities_are_enforced_before_execution() {
    let root = Tree::new();
    assert_eq!(
        testing::prepare(&root.0).unwrap_err().diagnostic.code,
        "E0813"
    );
    root.file("a.test.origin", "assert(true);");
    root.file("b.test.origin", "assert(true);");
    for limits in [
        Limits {
            tests: 1,
            ..Limits::default()
        },
        Limits {
            entries: 1,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            testing::prepare_with_limits(&root.0, limits)
                .unwrap_err()
                .diagnostic
                .code,
            "E0811"
        );
    }
    assert_eq!(
        testing::prepare_with_limits(
            &root.0,
            Limits {
                source_bytes: 0,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0812"
    );
    let report = testing::prepare_with_limits(
        &root.0,
        Limits {
            trace_bytes: testing::CASE_TRACE_RESERVATION - 1,
            ..Limits::default()
        },
    )
    .unwrap()
    .run(Options::default())
    .unwrap();
    assert_eq!(report.status, Status::Stopped);
    assert_eq!(report.summary.skipped, 2);
    assert_eq!(report.usage.trace_bytes, 0);
    assert!(matches!(
        report.cases[0].outcome,
        Outcome::Skipped {
            reason: SkipReason::TraceCapacity
        }
    ));
    let report = testing::prepare_with_limits(
        &root.0,
        Limits {
            trace_bytes: testing::CASE_TRACE_RESERVATION,
            ..Limits::default()
        },
    )
    .unwrap()
    .run(Options::default())
    .unwrap();
    assert_eq!(report.summary.passed, 1);
    assert_eq!(report.summary.skipped, 1);
}
#[test]
fn excluded_build_directories_do_not_add_tests() {
    let root = Tree::new();
    root.file("ok.test.origin", "assert(true);");
    for dir in ["target", "artifacts", "node_modules", ".git", ".codex"] {
        root.file(&format!("{dir}/bad.test.origin"), "assert(false);");
    }
    assert_eq!(
        testing::prepare(&root.0).unwrap().entries(),
        ["ok.test.origin"]
    );
}
#[test]
fn each_case_has_fresh_authority_budgets_and_all_exit_resource_cleanup() {
    let root = Tree::new();
    root.file("input.txt", "one\ntwo\n");
    let prefix = "import \"std:fs\" as fs;import \"std:result\" as r;match fs.read_root(){r.Result::Ok{value:root}=>{using file=fs.open_read(root,\"input.txt\"){";
    let suffix = "}else error{assert(false);}}r.Result::Err{error:e}=>{assert(false);}}";
    root.file(
        "a.test.origin",
        &(prefix.to_owned() + "assert(false);" + suffix),
    );
    root.file(
        "b.test.origin",
        &(prefix.to_owned() + "assert(true);" + suffix),
    );
    for engine in [Engine::Ast, Engine::IrVm, Engine::IrReference] {
        let report = testing::prepare(&root.0)
            .unwrap()
            .run(Options {
                engine,
                explicit_io: true,
                read_root: Some(root.0.clone()),
                ..Options::default()
            })
            .unwrap();
        assert_eq!(report.summary.failed, 1);
        assert_eq!(report.summary.passed, 1);
        for case in report.cases {
            let io = match case.outcome {
                Outcome::Passed { io, .. } | Outcome::Failed { io: Some(io), .. } => io,
                _ => panic!("expected execution"),
            };
            assert_eq!(io.resources.opened_handles, 1);
            assert_eq!(io.resources.closed_handles, 1);
            assert_eq!(io.resources.live_handles, 0);
            assert_eq!(io.authority.events[0].scope, Some(1));
            assert_eq!(io.resources.events[0].resource, 1);
        }
    }
}
#[cfg(windows)]
#[test]
#[ignore = "requires Windows junction creation permission; managed host denies mklink /J"]
fn discovery_rejects_junctions_and_snapshot_rejects_excluded_import_escape() {
    let root = Tree::new();
    let outside = Tree::new();
    root.file("ok.test.origin", "assert(true);");
    outside.file("secret.origin", "fn n()->Int{return 42;}");
    let create = |name: &str| {
        let link = root.0.join(name);
        let result = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside.0)
            .output()
            .unwrap();
        assert!(result.status.success(), "{:?}", result);
        link
    };
    let link = create("external");
    let result = testing::prepare(&root.0);
    fs::remove_dir(link).unwrap();
    assert_eq!(result.unwrap_err().diagnostic.code, "E0810");
    root.file(
        "escape.test.origin",
        "import \"artifacts/secret.origin\" as secret;print(secret.n());",
    );
    let link = create("artifacts");
    let report = testing::prepare(&root.0)
        .unwrap()
        .run(Options::default())
        .unwrap();
    fs::remove_dir(link).unwrap();
    assert_eq!(report.summary.failed, 1);
    assert!(report.input_errors["artifacts/secret.origin"].contains("escapes"));
    assert!(!report.sources.contains_key("artifacts/secret.origin"));
}
#[test]
fn lexical_import_escape_and_unreadable_inputs_stay_compile_failures() {
    let root = Tree::new();
    root.file(
        "a.test.origin",
        "import \"../outside.origin\" as foreign;print(foreign.n());",
    );
    root.file(
        "b.test.origin",
        "import \"bad.origin\" as bad;print(bad.n());",
    );
    fs::write(root.0.join("bad.origin"), [0xff]).unwrap();
    let report = testing::prepare(&root.0)
        .unwrap()
        .run(Options::default())
        .unwrap();
    assert_eq!(report.summary.failed, 2);
    assert_eq!(report.summary.passed, 0);
    assert!(!report.sources.contains_key("bad.origin"));
    assert!(report.input_errors["bad.origin"].contains("UTF-8"));
    assert!(matches!(
        report.cases[0].outcome,
        Outcome::Failed {
            phase: testing::Phase::Compile,
            ..
        }
    ));
}
#[test]
fn source_aliases_and_exact_snapshot_capacity_are_not_silent() {
    let root = Tree::new();
    root.file(
        "a.test.origin",
        "import \"lib.origin\" as lib;assert(lib.n()==7);",
    );
    root.file(
        "b.test.origin",
        "import \"LIB.origin\" as lib;assert(lib.n()==7);",
    );
    root.file("lib.origin", "fn n()->Int{return 7;}");
    let suite = testing::prepare(&root.0).unwrap();
    let count = suite.sources().len() + 1;
    let bytes = suite.sources().values().map(String::len).sum();
    let report = suite.run(Options::default()).unwrap();
    assert_eq!(report.summary.failed, 1);
    assert!(report.input_errors["LIB.origin"].contains("letter case"));
    let exact = Limits {
        sources: count,
        source_bytes: bytes,
        ..Limits::default()
    };
    assert!(testing::prepare_with_limits(&root.0, exact).is_ok());
    assert_eq!(
        testing::prepare_with_limits(
            &root.0,
            Limits {
                source_bytes: bytes - 1,
                ..exact
            }
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0812"
    );
    assert_eq!(
        testing::prepare_with_limits(
            &root.0,
            Limits {
                sources: count - 1,
                ..exact
            }
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0812"
    );
}
#[cfg(unix)]
#[test]
fn unix_discovery_rejects_links_and_literal_backslash_paths() {
    let root = Tree::new();
    let outside = Tree::new();
    root.file("ok.test.origin", "assert(true);");
    let link = root.0.join("external");
    std::os::unix::fs::symlink(&outside.0, &link).unwrap();
    let result = testing::prepare(&root.0);
    fs::remove_file(link).unwrap();
    assert_eq!(result.unwrap_err().diagnostic.code, "E0810");
    root.file("literal\\name.test.origin", "assert(true);");
    assert_eq!(
        testing::prepare(&root.0).unwrap_err().diagnostic.code,
        "E0810"
    );
}
