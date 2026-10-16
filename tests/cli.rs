use serde_json::Value;
use std::{
    fs,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_origin"))
        .args(args)
        .output()
        .unwrap()
}
fn json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn test_command_reports_exact_sources_and_validates_its_flags() {
    let output = cli(&["test", "examples/testing", "--ir-vm", "--metrics", "--json"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let value = json(&output);
    assert_eq!(value["schema_version"], "origin.tests/0.2");
    assert_eq!(value["status"], "passed");
    assert_eq!(value["summary"]["passed"], 2);
    assert!(
        value["sources"]
            .as_object()
            .unwrap()
            .contains_key("nested/collections.test.origin")
    );
    assert!(value["cases"][0]["outcome"]["vm"].is_object());
    for flags in [
        vec!["--fail-fast", "--fail-fast"],
        vec!["--ir-vm", "--ir-reference"],
        vec!["--allow-read"],
    ] {
        let mut args = vec!["test", "examples/testing"];
        args.extend(flags);
        assert_eq!(cli(&args).status.code(), Some(2));
    }
    assert_eq!(
        cli(&["run", "examples/hello.origin", "--fail-fast"])
            .status
            .code(),
        Some(2)
    );
}
#[test]
fn native_queries_emit_reviewable_source_and_reject_execution_options() {
    for command in ["native", "project-native"] {
        let output = cli(&[command, "examples/hello.origin", "--json"]);
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        let value = json(&output);
        assert_eq!(value["schema_version"], "origin.native/0.2");
        assert_eq!(value["runtime_abi"], "origin.native-runtime/2");
        assert!(
            value["rust_source"]
                .as_str()
                .unwrap()
                .contains("static PROGRAM:")
        );
        let text = cli(&[command, "examples/hello.origin"]);
        assert!(text.status.success());
        assert_eq!(
            String::from_utf8(text.stdout).unwrap().trim_end(),
            value["rust_source"].as_str().unwrap().trim_end()
        );
        for option in ["--metrics", "--ir-vm", "--ir-reference", "--explicit-io"] {
            assert_eq!(
                cli(&[command, "examples/hello.origin", option])
                    .status
                    .code(),
                Some(2)
            );
        }
    }
}
#[test]
fn recursive_debug_cli_reaches_logical_depth_guard_on_a_bounded_stack() {
    let path = std::env::temp_dir().join(format!("origin-depth-{}.origin", std::process::id()));
    fs::write(
        &path,
        "fn recurse(n:Int)->Int{return recurse(n+1);}print(recurse(0));",
    )
    .unwrap();
    let mut previous = None;
    for mode in [None, Some("--ir-vm"), Some("--ir-reference")] {
        let mut args = vec!["run", path.to_str().unwrap(), "--metrics"];
        if let Some(mode) = mode {
            args.push(mode);
        }
        args.push("--json");
        let output = cli(&args);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let mut value = json(&output);
        assert_eq!(value["diagnostics"][0]["code"], "E0301");
        assert_eq!(value["metrics"]["peak_depth"], 96);
        value.as_object_mut().unwrap().remove("vm");
        value["metrics"]
            .as_object_mut()
            .unwrap()
            .remove("elapsed_ns");
        if let Some(expected) = &previous {
            assert_eq!(expected, &value);
        }
        previous = Some(value);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn run_and_check_have_real_exit_status_and_output() {
    let output = cli(&["run", "examples/hello.origin", "--json"]);
    assert!(output.status.success());
    assert_eq!(
        json(&output)["output"],
        serde_json::json!(["Hello from ORIGIN", "42", "true"])
    );
    let output = cli(&["check", "examples/hello.origin", "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["diagnostics"], serde_json::json!([]));
}

#[test]
fn records_execute_through_project_cli_and_expose_checked_field_metadata() {
    let output = cli(&["project-run", "examples/records/main.origin", "--json"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let value = json(&output);
    assert_eq!(value["schema_version"], "origin.execution/0.17");
    assert_eq!(
        &value["output"].as_array().unwrap()[2..],
        serde_json::json!(["730", "655"]).as_array().unwrap()
    );
    let output = cli(&["project-inspect", "examples/records/main.origin"]);
    assert!(output.status.success());
    let inspection = json(&output);
    assert_eq!(inspection["schema_version"], "origin.project/0.16");
    let model = inspection["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "models.origin")
        .unwrap();
    assert_eq!(model["semantic"]["records"].as_array().unwrap().len(), 2);
    assert!(
        model["semantic"]["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["kind"] == "field" && s["name"] == "quantity")
    );
    let ast = cli(&["ast", "examples/records/models.origin"]);
    assert!(ast.status.success());
    assert_eq!(
        json(&ast)["program"]["records"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn recoverable_error_program_finishes_and_exposes_enum_pattern_metadata() {
    let output = cli(&["project-run", "examples/errors/main.origin", "--json"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(json(&output)["output"][2], "all rows processed");
    let output = cli(&["project-inspect", "examples/errors/main.origin"]);
    assert!(output.status.success());
    let inspection = json(&output);
    let module = inspection["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "numbers.origin")
        .unwrap();
    assert_eq!(module["semantic"]["enums"].as_array().unwrap().len(), 2);
    assert!(
        module["semantic"]["references"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["role"] == "pattern")
    );
}

#[test]
fn structured_diagnostic_matches_golden_contract() {
    let output = cli(&["check", "examples/invalid.origin", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let expected: Value = serde_json::from_str(include_str!("fixtures/diagnostic.json")).unwrap();
    assert_eq!(json(&output), expected);
}

#[test]
fn human_diagnostic_includes_source_and_location() {
    let output = cli(&["check", "examples/invalid.origin"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("examples/invalid.origin:2:19"));
    assert!(stderr.contains("E0203"));
    assert!(stderr.contains("forty-two"));
}

#[test]
fn syntax_and_semantic_views_are_parseable_and_repeatable() {
    for command in ["ast", "inspect"] {
        let one = cli(&[command, "examples/hello.origin"]);
        let two = cli(&[command, "examples/hello.origin"]);
        assert!(one.status.success());
        assert_eq!(one.stdout, two.stdout);
        assert!(
            json(&one)["schema_version"]
                .as_str()
                .unwrap()
                .starts_with("origin.")
        );
    }
}

#[test]
fn io_and_usage_failures_are_visible() {
    let output = cli(&["check", "does-not-exist.origin", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0900");
    assert_eq!(cli(&["check"]).status.code(), Some(2));
    assert_eq!(
        cli(&["check", "examples/hello.origin", "--wat"])
            .status
            .code(),
        Some(2)
    );
    assert!(cli(&["--help"]).status.success());
}

#[test]
fn cli_rename_is_validated_preview_and_does_not_write_source() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "origin-rename-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let source_path = dir.join("input.origin");
    let request_path = dir.join("request.json");
    let source = "let x = 1; print(x);";
    fs::write(&source_path, source).unwrap();
    fs::write(&request_path, serde_json::json!({"schema_version":"origin.rename/0.18", "expected_source":source,"symbol_id":"s4","new_name":"answer"}).to_string()).unwrap();
    let output = cli(&[
        "rename",
        source_path.to_str().unwrap(),
        request_path.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        json(&output)["new_source"],
        "let answer = 1; print(answer);"
    );
    assert_eq!(fs::read_to_string(&source_path).unwrap(), source);
    fs::write(&request_path, "{broken}").unwrap();
    let output = cli(&[
        "rename",
        source_path.to_str().unwrap(),
        request_path.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0407");
    fs::remove_file(source_path).unwrap();
    fs::remove_file(request_path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn project_cli_checks_executes_and_inspects_real_imported_files() {
    let output = cli(&["project-run", "examples/project/main.origin", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        json(&output)["output"],
        serde_json::json!(["3628800", "21", "true"])
    );
    let output = cli(&["project-check", "examples/project/main.origin", "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["diagnostics"], serde_json::json!([]));
    let one = cli(&["project-inspect", "examples/project/main.origin"]);
    let two = cli(&["project-inspect", "examples/project/main.origin"]);
    assert!(one.status.success());
    assert_eq!(one.stdout, two.stdout);
    assert_eq!(json(&one)["modules"].as_array().unwrap().len(), 3);
    assert_eq!(
        cli(&["project-rename", "examples/project/main.origin"])
            .status
            .code(),
        Some(2)
    );
    let version = cli(&["--version"]);
    assert!(version.status.success());
    assert!(
        String::from_utf8(version.stdout)
            .unwrap()
            .contains(env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn project_cli_attributes_imported_errors_and_enforces_root_boundary() {
    let dir = std::env::temp_dir().join(format!("origin-project-errors-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.origin");
    let library = dir.join("lib.origin");
    fs::write(&main, "import \"lib.origin\" as lib; print(lib.f(0));").unwrap();
    fs::write(&library, "fn f(n: Int) -> Int { return 9 / n; }").unwrap();
    let output = cli(&["project-run", main.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    assert_eq!(json(&output)["path"], "lib.origin");
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0304");
    fs::write(&library, "fn f(n: Int) -> Int { return false; }").unwrap();
    let output = cli(&["project-check", main.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("lib.origin:1:")
    );
    fs::write(&main, "import \"../outside.origin\" as outside;").unwrap();
    let output = cli(&["project-check", main.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0501");
    fs::remove_file(main).unwrap();
    fs::remove_file(library).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn project_cli_rename_previews_multiple_files_without_writing_any_source() {
    let dir = std::env::temp_dir().join(format!("origin-project-rename-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.origin");
    let library = dir.join("lib.origin");
    let request = dir.join("request.json");
    let main_source = "import \"lib.origin\" as lib; print(lib.f());";
    let library_source = "fn f() -> Int { return 42; }";
    fs::write(&main, main_source).unwrap();
    fs::write(&library, library_source).unwrap();
    fs::write(&request,serde_json::json!({"schema_version":"origin.project-rename/0.15","expected_sources":{"main.origin":main_source,"lib.origin":library_source},"symbol_id":"lib.origin#s3","new_name":"answer"}).to_string()).unwrap();
    let output = cli(&[
        "project-rename",
        main.to_str().unwrap(),
        request.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        json(&output)["new_sources"]["main.origin"]
            .as_str()
            .unwrap()
            .contains("lib.answer()")
    );
    assert_eq!(json(&output)["edits"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read_to_string(&main).unwrap(), main_source);
    assert_eq!(fs::read_to_string(&library).unwrap(), library_source);
    fs::write(&request, "{}").unwrap();
    let output = cli(&[
        "project-rename",
        main.to_str().unwrap(),
        request.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0407");
    fs::remove_file(main).unwrap();
    fs::remove_file(library).unwrap();
    fs::remove_file(request).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn collection_project_cli_executes_and_exposes_nested_type_and_intrinsic_contracts() {
    let output = cli(&["project-run", "examples/data/main.origin", "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["output"][1], "[-3, 0, 5, 7, 7, 12, 12]");
    let output = cli(&["project-inspect", "examples/data/main.origin"]);
    assert!(output.status.success());
    let value = json(&output);
    assert_eq!(value["schema_version"], "origin.project/0.16");
    let module = value["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "stats.origin")
        .unwrap();
    let symbols = module["semantic"]["symbols"].as_array().unwrap();
    let sorted = symbols.iter().find(|s| s["name"] == "sorted").unwrap();
    assert_eq!(sorted["ty"], serde_json::json!({"List":"Int"}));
    assert_eq!(sorted["parameters"], serde_json::json!([{"List":"Int"}]));
    let push = symbols.iter().find(|s| s["name"] == "push").unwrap();
    assert!(push["ty"].is_null());
    assert_eq!(
        push["builtin"]["result"],
        serde_json::json!({"kind":"argument","value":0})
    );
}

fn tooling_file(source: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "origin-tooling-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input.origin");
    fs::write(&path, source).unwrap();
    (dir, path)
}

#[test]
fn formatter_cli_previews_exact_source_and_supports_non_mutating_ci_checks() {
    let original = "let x=1; print(x);";
    let (dir, path) = tooling_file(original);
    let name = path.to_str().unwrap();
    let formatted = "let x = 1;\nprint(x);\n";
    let output = cli(&["fmt", name]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), formatted);
    let output = cli(&["fmt", name, "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["schema_version"], "origin.format/0.4");
    assert_eq!(json(&output)["base_source"], original);
    assert_eq!(json(&output)["formatted_source"], formatted);
    assert_eq!(json(&output)["changed"], true);
    let output = cli(&["fmt", name, "--check", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["diagnostics"][0]["code"], "E0601");
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    fs::write(&path, formatted).unwrap();
    let output = cli(&["fmt", name, "--check", "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["changed"], false);
    assert_eq!(fs::read_to_string(&path).unwrap(), formatted);
    assert_eq!(cli(&["fmt", name, "--write"]).status.code(), Some(2));
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn recovery_cli_exposes_multiple_syntax_errors_and_partial_source_without_writing() {
    let source = "// বাংলা\r\nlet x=;\nlet y=;\nprint(3);\n";
    let (dir, path) = tooling_file(source);
    let name = path.to_str().unwrap();
    let output = cli(&["recover", name, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let value = json(&output);
    assert_eq!(value["schema_version"], "origin.syntax-recovery/0.12");
    assert_eq!(value["source"], source);
    assert_eq!(value["diagnostics"].as_array().unwrap().len(), 2);
    assert_eq!(value["program"]["statements"].as_array().unwrap().len(), 1);
    assert_eq!(value["diagnostics_truncated"], false);
    let output = cli(&["recover", name]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(errors.matches("error[E0104]").count(), 2);
    assert!(errors.contains(":2:7:"));
    assert!(errors.contains(":3:7:"));
    assert_eq!(fs::read_to_string(&path).unwrap(), source);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn recovery_and_formatting_cli_do_not_claim_semantic_validation() {
    let source = "let x:Int=false;";
    let (dir, path) = tooling_file(source);
    let name = path.to_str().unwrap();
    let output = cli(&["recover", name, "--json"]);
    assert!(output.status.success());
    assert_eq!(json(&output)["diagnostics"], serde_json::json!([]));
    assert_eq!(cli(&["check", name]).status.code(), Some(1));
    assert!(cli(&["fmt", name]).status.success());
    fs::write(&path, "let x=;").unwrap();
    let output = cli(&["fmt", name, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(json(&output)["schema_version"], "origin.diagnostics/0.17");
    assert!(json(&output).get("formatted_source").is_none());
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn explicit_io_cli_reports_root_authority_denial_separately_from_file_operations() {
    let output = cli(&[
        "project-run",
        "examples/authority/main.origin",
        "--explicit-io",
        "--json",
    ]);
    assert!(output.status.success());
    let value = json(&output);
    assert_eq!(value["schema_version"], "origin.execution/0.17");
    assert_eq!(value["io"]["policy"], "explicit_authority");
    assert_eq!(value["io"]["attempted_operations"], 0);
    assert_eq!(value["io"]["authority"]["attempted_operations"], 1);
    assert_eq!(value["output"], serde_json::json!(["AuthorityDenied{}"]));
}
#[test]
fn explicit_io_flag_validation_rejects_duplicates_wrong_commands_and_missing_roots() {
    for args in [
        vec![
            "project-run",
            "examples/authority/main.origin",
            "--explicit-io",
            "--explicit-io",
        ],
        vec!["run", "examples/hello.origin", "--explicit-io"],
        vec![
            "project-run",
            "examples/authority/main.origin",
            "--allow-read",
            "--explicit-io",
        ],
    ] {
        assert_eq!(cli(&args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn metrics_flag_reports_measurements_without_changing_program_stdout() {
    let plain = cli(&["run", "examples/hello.origin", "--json"]);
    let measured = cli(&["run", "examples/hello.origin", "--metrics", "--json"]);
    assert!(measured.status.success() && measured.stderr.is_empty());
    assert_eq!(json(&plain)["output"], json(&measured)["output"]);
    assert!(json(&plain).get("metrics").is_none());
    assert!(json(&measured)["metrics"]["steps"].as_u64().unwrap() > 0);
    let human = cli(&["run", "examples/hello.origin", "--metrics"]);
    assert!(human.status.success());
    assert_eq!(human.stdout, cli(&["run", "examples/hello.origin"]).stdout);
    assert!(
        String::from_utf8(human.stderr)
            .unwrap()
            .contains("execution:")
    );
}

#[test]
fn project_metrics_expose_native_callbacks() {
    let result = cli(&[
        "project-run",
        "examples/performance/lists.origin",
        "--metrics",
        "--json",
    ]);
    assert!(result.status.success());
    assert_eq!(json(&result)["output"], serde_json::json!(["128"]));
    assert_eq!(json(&result)["metrics"]["native_callbacks"], 128);
}

#[test]
fn metrics_flags_reject_duplicates_and_non_execution_commands() {
    for args in [
        vec!["run", "examples/hello.origin", "--metrics", "--metrics"],
        vec!["check", "examples/hello.origin", "--metrics"],
        vec![
            "project-effects",
            "examples/performance/lists.origin",
            "--metrics",
        ],
        vec![
            "project-run",
            "examples/performance/lists.origin",
            "--metrics",
            "--metrics",
        ],
    ] {
        assert_eq!(cli(&args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn direct_ir_flag_is_explicit_reports_capacity_and_rejects_conflicting_modes() {
    let ast = cli(&["run", "examples/hello.origin", "--json"]);
    let direct = cli(&[
        "run",
        "examples/hello.origin",
        "--ir-vm",
        "--metrics",
        "--json",
    ]);
    assert!(direct.status.success());
    let result = json(&direct);
    assert_eq!(result["output"], json(&ast)["output"]);
    assert_eq!(result["vm"]["live_slot_limit"], 65536);
    assert!(result["metrics"].is_object());
    assert!(json(&ast).get("vm").is_none());
    for flags in [
        vec!["--ir-vm", "--ir-vm"],
        vec!["--ir-vm", "--ir-reference"],
        vec!["--ir-reference", "--ir-vm"],
    ] {
        let mut args = vec!["run", "examples/hello.origin"];
        args.extend(flags);
        assert_eq!(cli(&args).status.code(), Some(2));
    }
    assert_eq!(
        cli(&["ir", "examples/hello.origin", "--ir-vm"])
            .status
            .code(),
        Some(2)
    );
}
