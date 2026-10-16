use origin_lang::{
    project, protocol,
    transaction::{self, ApplyRequest, Event},
};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Tree(PathBuf);
impl Tree {
    fn new() -> Self {
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-cli-tests");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("lib.origin"), "fn twice(n:Int)->Int{return n*2;}").unwrap();
        fs::write(
            path.join("main.origin"),
            "import \"lib.origin\" as math;print(math.twice(21));",
        )
        .unwrap();
        fs::write(path.join("numbers.test.origin"), "assert(2*3==6);").unwrap();
        Self(path)
    }

    fn request(&self) -> ApplyRequest {
        let compilation = project::load(self.0.join("main.origin")).unwrap();
        let symbol_id = compilation.modules()["lib.origin"]
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == "twice")
            .unwrap()
            .id
            .clone();
        let rename = project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: compilation.sources(),
            symbol_id,
            new_name: "doubled".into(),
        };
        let preview = project::rename(&compilation, &rename).unwrap();
        ApplyRequest {
            schema_version: protocol::APPLY_SCHEMA.into(),
            compiler_version: env!("CARGO_PKG_VERSION").into(),
            entry: "main.origin".into(),
            expected_sources: rename.expected_sources,
            symbol_id: rename.symbol_id,
            new_name: rename.new_name,
            reviewed_sources: preview.new_sources,
        }
    }

    fn save(&self, name: &str, value: &impl serde::Serialize) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
        path
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-cli-tests"),
        )
        .unwrap();
        let path = fs::canonicalize(&self.0).unwrap();
        assert!(
            path.starts_with(&parent)
                && path != parent
                && path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("case-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}

fn origin(command: &str, target: &Path, request: Option<&Path>, machine: bool) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_origin"));
    child.arg(command).arg(target);
    if let Some(request) = request {
        child.arg(request);
    }
    if machine {
        child.arg("--json");
    }
    child.output().unwrap()
}

fn success(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn error(output: Output, code: &str) -> Value {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["schema_version"], protocol::DIAGNOSTICS_SCHEMA);
    assert_eq!(value["diagnostics"][0]["code"], code, "{value}");
    value
}

#[test]
fn apply_command_checks_the_reviewed_rename_and_emits_json_without_a_flag() {
    let tree = Tree::new();
    let request = tree.request();
    let request_path = tree.save("apply.json", &request);
    let result = success(origin("project-apply", &tree.0, Some(&request_path), false));
    assert_eq!(result["schema_version"], protocol::APPLY_RESULT_SCHEMA);
    assert_eq!(result["action"], "apply");
    assert_eq!(
        result["changed_files"],
        json!(["lib.origin", "main.origin"])
    );
    assert_eq!(result["pending_cleanup"], false);
    assert_eq!(result["sources"], json!(request.reviewed_sources));
    for (path, expected) in &request.reviewed_sources {
        assert_eq!(fs::read_to_string(tree.0.join(path)).unwrap(), *expected);
    }
    assert_eq!(
        success(origin(
            "project-run",
            &tree.0.join("main.origin"),
            None,
            true
        ))["output"],
        json!(["42"])
    );
    error(
        origin("project-apply", &tree.0, Some(&request_path), true),
        "E0822",
    );

    let tree = Tree::new();
    let mut request = tree.request();
    request
        .reviewed_sources
        .get_mut("lib.origin")
        .unwrap()
        .push_str("// unrelated\n");
    let request_path = tree.save("unreviewed.json", &request);
    error(
        origin("project-apply", &tree.0, Some(&request_path), true),
        "E0822",
    );
    assert_eq!(
        fs::read_to_string(tree.0.join("lib.origin")).unwrap(),
        request.expected_sources["lib.origin"]
    );
}

#[test]
fn pending_preparation_blocks_source_commands_but_allows_inspection_and_discard() {
    let tree = Tree::new();
    fs::create_dir(tree.0.join(".origin-edit")).unwrap();
    for (command, target) in [
        ("check", tree.0.join("lib.origin")),
        ("project-check", tree.0.join("main.origin")),
        ("test", tree.0.clone()),
    ] {
        error(origin(command, &target, None, true), "E0820");
    }
    let inspection = success(origin("project-edit-inspect", &tree.0, None, false));
    assert_eq!(
        inspection["schema_version"],
        protocol::EDIT_INSPECTION_SCHEMA
    );
    assert_eq!(inspection["journal"], Value::Null);
    assert_eq!(inspection["current_hex"], json!({}));
    assert_eq!(
        inspection["suggested_recovery"]["action"],
        "discard_preparation"
    );
    let path = tree.save("recover.json", &inspection["suggested_recovery"]);
    let recovery = success(origin("project-edit-recover", &tree.0, Some(&path), false));
    assert_eq!(recovery["schema_version"], protocol::RECOVERY_RESULT_SCHEMA);
    assert_eq!(recovery["result"], Value::Null);
    assert!(!tree.0.join(".origin-edit").exists());
    assert_eq!(
        success(origin(
            "project-run",
            &tree.0.join("main.origin"),
            None,
            true
        ))["output"],
        json!(["42"])
    );
}

#[test]
fn transaction_cli_crash_child() {
    let Some(root) = std::env::var_os("ORIGIN_TRANSACTION_CLI_CHILD_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let request: ApplyRequest =
        serde_json::from_slice(&fs::read(root.join("apply.json")).unwrap()).unwrap();
    transaction::apply_observed(&root, &request, |event| {
        if matches!(event, Event::AfterTruncate { .. }) {
            std::process::exit(73);
        }
        Ok(())
    })
    .unwrap();
    panic!("transaction crash event was not reached");
}

#[test]
fn cli_can_inspect_partial_disk_bytes_and_complete_an_interrupted_edit() {
    let tree = Tree::new();
    let request = tree.request();
    tree.save("apply.json", &request);
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "transaction_cli_crash_child", "--nocapture"])
        .env("ORIGIN_TRANSACTION_CLI_CHILD_ROOT", &tree.0)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(73), "{child:?}");
    error(
        origin("project-check", &tree.0.join("main.origin"), None, true),
        "E0820",
    );
    let inspection = success(origin("project-edit-inspect", &tree.0, None, true));
    assert_eq!(inspection["journal"]["state"], "prepared");
    assert_eq!(inspection["current_hex"]["lib.origin"], "");
    let mut recovery = inspection["suggested_recovery"].clone();
    recovery["action"] = "complete".into();
    let path = tree.save("recover.json", &recovery);
    let result = success(origin("project-edit-recover", &tree.0, Some(&path), true));
    assert_eq!(result["result"]["action"], "complete");
    assert_eq!(result["result"]["sources"], json!(request.reviewed_sources));
    assert_eq!(result["result"]["pending_cleanup"], false);
    if let Some(root) = std::env::var_os("ORIGIN_ARTIFACT_DIR") {
        let path = PathBuf::from(root).join("transaction-recovery");
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("cli-complete.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
    }
    assert_eq!(
        success(origin(
            "project-run",
            &tree.0.join("main.origin"),
            None,
            true
        ))["output"],
        json!(["42"])
    );
}

#[test]
fn transaction_commands_reject_unknown_wire_fields_and_do_not_accept_callbacks() {
    let tree = Tree::new();
    let request = tree.request();
    let mut value = serde_json::to_value(&request).unwrap();
    value["observer"] = json!({"event": "after_truncate", "action": "exit"});
    let path = tree.save("callback.json", &value);
    error(origin("project-apply", &tree.0, Some(&path), true), "E0407");
    assert!(!tree.0.join(".origin-edit").exists());
    value.as_object_mut().unwrap().remove("observer");
    value["schema_version"] = "origin.project-apply/999".into();
    let path = tree.save("future.json", &value);
    error(origin("project-apply", &tree.0, Some(&path), true), "E0821");
    assert!(!tree.0.join(".origin-edit").exists());
    for (path, expected) in &request.expected_sources {
        assert_eq!(fs::read_to_string(tree.0.join(path)).unwrap(), *expected);
    }

    fs::create_dir(tree.0.join(".origin-edit")).unwrap();
    let inspection = success(origin("project-edit-inspect", &tree.0, None, true));
    let mut recovery = inspection["suggested_recovery"].clone();
    recovery["unchecked"] = true.into();
    let path = tree.save("unknown-recovery.json", &recovery);
    error(
        origin("project-edit-recover", &tree.0, Some(&path), true),
        "E0407",
    );
    assert!(tree.0.join(".origin-edit").exists());
    let path = tree.save("valid-recovery.json", &inspection["suggested_recovery"]);
    success(origin("project-edit-recover", &tree.0, Some(&path), true));
}

#[test]
fn transaction_command_arity_is_explicit() {
    for args in [
        vec![OsStr::new("project-apply"), OsStr::new("root")],
        vec![OsStr::new("project-edit-recover"), OsStr::new("root")],
        vec![
            OsStr::new("project-edit-inspect"),
            OsStr::new("root"),
            OsStr::new("extra"),
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_origin"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .contains("project-edit-inspect ROOT")
        );
    }
}
