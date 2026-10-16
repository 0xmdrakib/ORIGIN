use origin_lang::{
    project, protocol,
    transaction::{self, Action, ApplyRequest, Event},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Tree(PathBuf);
impl Tree {
    fn new() -> Self {
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-tests");
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn sources(&self) {
        fs::write(
            self.0.join("lib.origin"),
            "fn twice(n:Int)->Int{return n*2;}",
        )
        .unwrap();
        fs::write(
            self.0.join("main.origin"),
            "import \"lib.origin\" as math;print(math.twice(21));",
        )
        .unwrap();
    }
    fn request(&self) -> ApplyRequest {
        let project = project::load(self.0.join("main.origin")).unwrap();
        let symbol = project.modules()["lib.origin"]
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == "twice")
            .unwrap();
        let base = project.sources();
        let rename = project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: base.clone(),
            symbol_id: symbol.id.clone(),
            new_name: "doubled".into(),
        };
        let preview = project::rename(&project, &rename).unwrap();
        ApplyRequest {
            schema_version: protocol::APPLY_SCHEMA.into(),
            compiler_version: env!("CARGO_PKG_VERSION").into(),
            entry: "main.origin".into(),
            expected_sources: base,
            symbol_id: rename.symbol_id,
            new_name: rename.new_name,
            reviewed_sources: preview.new_sources,
        }
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-tests"),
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
#[test]
fn checked_disk_rename_preserves_execution_and_rejects_stale_and_unreviewed_data() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    let report = transaction::apply(&tree.0, &request).unwrap();
    assert_eq!(report.changed_files, ["lib.origin", "main.origin"]);
    assert!(!report.pending_cleanup);
    assert_eq!(
        project::load(tree.0.join("main.origin"))
            .unwrap()
            .run()
            .unwrap(),
        ["42"]
    );
    assert!(!tree.0.join(".origin-edit").exists());
    assert_eq!(
        transaction::apply(&tree.0, &request)
            .unwrap_err()
            .diagnostic
            .code,
        "E0822"
    );
    let tree = Tree::new();
    tree.sources();
    let mut request = tree.request();
    request
        .reviewed_sources
        .get_mut("lib.origin")
        .unwrap()
        .push_str("// not reviewed rename\n");
    assert_eq!(
        transaction::apply(&tree.0, &request)
            .unwrap_err()
            .diagnostic
            .code,
        "E0822"
    );
    assert_eq!(
        fs::read_to_string(tree.0.join("lib.origin")).unwrap(),
        request.expected_sources["lib.origin"]
    );
}
#[test]
fn injected_write_failure_restores_every_source_before_returning_primary_error() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    let error = transaction::apply_observed(&tree.0, &request, |event| {
        if matches!(event, Event::AfterChunk { .. }) {
            Err("injected write interruption".into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(error.diagnostic.code, "E0824");
    assert!(error.diagnostic.message.contains("injected"));
    for (path, source) in &request.expected_sources {
        assert_eq!(fs::read_to_string(tree.0.join(path)).unwrap(), *source);
    }
    assert!(!tree.0.join(".origin-edit").exists());
}
#[test]
#[cfg_attr(
    windows,
    ignore = "managed Windows host denies hard-link creation; Unix test remains enabled"
)]
fn changed_hardlinked_sources_cannot_write_an_alias() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    let alias = tree.0.join("alias.txt");
    fs::hard_link(tree.0.join("lib.origin"), &alias).unwrap();
    let error = transaction::apply(&tree.0, &request).unwrap_err();
    assert_eq!(error.diagnostic.code, "E0821");
    assert_eq!(
        fs::read_to_string(alias).unwrap(),
        request.expected_sources["lib.origin"]
    );
    assert!(!tree.0.join(".origin-edit").exists());
}
#[test]
fn transaction_crash_child() {
    let Some(root) = std::env::var_os("ORIGIN_TRANSACTION_CHILD_ROOT") else {
        return;
    };
    let request: ApplyRequest =
        serde_json::from_slice(&fs::read(PathBuf::from(&root).join("request.json")).unwrap())
            .unwrap();
    let mode = std::env::var("ORIGIN_TRANSACTION_CHILD_MODE").unwrap();
    transaction::apply_observed(PathBuf::from(root), &request, |event| {
        if mode == "restore" && matches!(event, Event::AfterTruncate { .. }) {
            return Err("trigger ordinary rollback before process exit".into());
        }
        let stop = match mode.as_str() {
            "prepare" => matches!(event, Event::Prepared),
            "truncate" => matches!(event, Event::AfterTruncate { .. }),
            "chunk" => matches!(event, Event::AfterChunk { .. }),
            "sync" => matches!(event, Event::AfterSync { .. }),
            "commit" => matches!(event, Event::Committed),
            "restore" => matches!(event, Event::Restored),
            _ => false,
        };
        if stop {
            std::process::exit(73);
        }
        Ok(())
    })
    .unwrap();
    panic!("crash event was not reached");
}
fn crash(tree: &Tree, request: &ApplyRequest, mode: &str) {
    fs::write(
        tree.0.join("request.json"),
        serde_json::to_vec(request).unwrap(),
    )
    .unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "transaction_crash_child", "--nocapture"])
        .env("ORIGIN_TRANSACTION_CHILD_ROOT", &tree.0)
        .env("ORIGIN_TRANSACTION_CHILD_MODE", mode)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(73), "{child:?}");
}
#[test]
fn actual_process_exit_can_be_inspected_and_explicitly_rolled_back_or_completed() {
    for mode in ["prepare", "truncate", "chunk", "sync", "commit", "restore"] {
        for action in [Action::Rollback, Action::Complete] {
            let tree = Tree::new();
            tree.sources();
            let request = tree.request();
            crash(&tree, &request, mode);
            assert_eq!(
                project::load(tree.0.join("main.origin"))
                    .unwrap_err()
                    .diagnostic
                    .code,
                "E0820"
            );
            assert_eq!(
                transaction::read_source(tree.0.join("lib.origin"))
                    .unwrap_err()
                    .code,
                "E0820"
            );
            let inspection = transaction::inspect(&tree.0).unwrap();
            assert!(inspection.journal.is_some());
            assert_eq!(
                inspection.suggested_recovery.action,
                if mode == "commit" {
                    Action::Complete
                } else {
                    Action::Rollback
                }
            );
            let archive = std::env::var_os("ORIGIN_ARTIFACT_DIR").map(|root| {
                PathBuf::from(root)
                    .join("transaction-recovery")
                    .join(format!(
                        "{mode}-{}",
                        if action == Action::Rollback {
                            "rollback"
                        } else {
                            "complete"
                        }
                    ))
            });
            if let Some(path) = &archive {
                fs::create_dir_all(path).unwrap();
                fs::write(
                    path.join("journal.json"),
                    serde_json::to_vec_pretty(inspection.journal.as_ref().unwrap()).unwrap(),
                )
                .unwrap();
                fs::write(
                    path.join("inspection.json"),
                    serde_json::to_vec_pretty(&inspection).unwrap(),
                )
                .unwrap();
            }
            let mut recovery = inspection.suggested_recovery;
            recovery.action = action;
            if let Some(path) = &archive {
                fs::write(
                    path.join("recovery.json"),
                    serde_json::to_vec_pretty(&recovery).unwrap(),
                )
                .unwrap();
            }
            let report = transaction::recover(&tree.0, &recovery).unwrap().unwrap();
            if let Some(path) = &archive {
                fs::write(
                    path.join("report.json"),
                    serde_json::to_vec_pretty(&report).unwrap(),
                )
                .unwrap();
            }
            assert!(!report.pending_cleanup);
            let expected = if action == Action::Rollback {
                &request.expected_sources
            } else {
                &request.reviewed_sources
            };
            for (path, text) in expected {
                assert_eq!(fs::read_to_string(tree.0.join(path)).unwrap(), *text);
            }
            assert_eq!(
                project::load(tree.0.join("main.origin"))
                    .unwrap()
                    .run()
                    .unwrap(),
                ["42"]
            );
        }
    }
}
#[test]
fn recovery_does_not_overwrite_an_edit_made_after_inspection() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    crash(&tree, &request, "truncate");
    let recovery = transaction::inspect(&tree.0).unwrap().suggested_recovery;
    let changed = "// user edit after crash\nfn twice(n:Int)->Int{return n*3;}";
    fs::write(tree.0.join("lib.origin"), changed).unwrap();
    assert_eq!(
        transaction::recover(&tree.0, &recovery)
            .unwrap_err()
            .diagnostic
            .code,
        "E0825"
    );
    assert_eq!(
        fs::read_to_string(tree.0.join("lib.origin")).unwrap(),
        changed
    );
    let fresh = transaction::inspect(&tree.0).unwrap().suggested_recovery;
    transaction::recover(&tree.0, &fresh).unwrap();
}

#[test]
fn live_write_owner_excludes_other_appliers_and_source_consumers() {
    let tree = Tree::new();
    tree.sources();
    fs::write(tree.0.join("check.test.origin"), "print(42);").unwrap();
    let request = tree.request();
    let mut checked = false;
    transaction::apply_observed(&tree.0, &request, |event| {
        if matches!(event, Event::Prepared) {
            assert_eq!(
                transaction::apply(&tree.0, &request)
                    .unwrap_err()
                    .diagnostic
                    .code,
                "E0820"
            );
            assert_eq!(
                transaction::inspect(&tree.0).unwrap_err().diagnostic.code,
                "E0820"
            );
            assert_eq!(
                project::load(tree.0.join("main.origin"))
                    .unwrap_err()
                    .diagnostic
                    .code,
                "E0820"
            );
            assert_eq!(
                transaction::read_source(tree.0.join("main.origin"))
                    .unwrap_err()
                    .code,
                "E0820"
            );
            assert_eq!(
                origin_lang::testing::prepare(&tree.0)
                    .unwrap_err()
                    .diagnostic
                    .code,
                "E0820"
            );
            checked = true;
        }
        Ok(())
    })
    .unwrap();
    assert!(checked);
    assert_eq!(
        project::load(tree.0.join("main.origin"))
            .unwrap()
            .run()
            .unwrap(),
        ["42"]
    );
}

#[test]
fn empty_preparation_and_unknown_control_entries_never_overwrite_source() {
    let tree = Tree::new();
    tree.sources();
    fs::create_dir(tree.0.join(".origin-edit")).unwrap();
    let inspection = transaction::inspect(&tree.0).unwrap();
    assert!(inspection.journal.is_none());
    assert_eq!(
        inspection.suggested_recovery.action,
        Action::DiscardPreparation
    );
    assert!(
        transaction::recover(&tree.0, &inspection.suggested_recovery)
            .unwrap()
            .is_none()
    );
    let request = tree.request();
    crash(&tree, &request, "sync");
    fs::write(tree.0.join(".origin-edit/unknown.txt"), "preserve").unwrap();
    assert_eq!(
        transaction::inspect(&tree.0).unwrap_err().diagnostic.code,
        "E0823"
    );
    assert_eq!(
        fs::read_to_string(tree.0.join(".origin-edit/unknown.txt")).unwrap(),
        "preserve"
    );
}

#[test]
fn transaction_input_rejects_duplicate_maps_unknown_fields_paths_and_versions() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    let text = serde_json::to_string(&request).unwrap();
    let duplicate = text.replacen(
        "\"expected_sources\":{",
        "\"expected_sources\":{\"main.origin\":\"\",",
        1,
    );
    assert!(serde_json::from_str::<ApplyRequest>(&duplicate).is_err());
    let mut value = serde_json::to_value(&request).unwrap();
    value["extra"] = true.into();
    assert!(serde_json::from_value::<ApplyRequest>(value).is_err());
    let mut invalid = request.clone();
    invalid
        .expected_sources
        .insert("../escape.origin".into(), "print(0);".into());
    assert_eq!(
        transaction::apply(&tree.0, &invalid)
            .unwrap_err()
            .diagnostic
            .code,
        "E0821"
    );
    let mut invalid = request.clone();
    invalid.compiler_version = "unreviewed-version".into();
    assert_eq!(
        transaction::apply(&tree.0, &invalid)
            .unwrap_err()
            .diagnostic
            .code,
        "E0821"
    );
    let mut invalid = request;
    invalid
        .expected_sources
        .insert("oversize.origin".into(), " ".repeat(1_048_577));
    assert_eq!(
        transaction::apply(&tree.0, &invalid)
            .unwrap_err()
            .diagnostic
            .code,
        "E0821"
    );
    assert!(!tree.0.join(".origin-edit").exists());
    assert!(serde_json::from_str::<transaction::RecoveryRequest>(r#"{"schema_version":"origin.edit-recovery/0.1","action":"discard_preparation","expected_current_hex":{}}"#).is_err());
}

#[test]
fn fresh_recovery_cannot_silently_discard_an_independent_dependency_edit() {
    let tree = Tree::new();
    tree.sources();
    fs::write(tree.0.join("keep.origin"), "fn number()->Int{return 0;}").unwrap();
    fs::write(tree.0.join("main.origin"), "import \"lib.origin\" as math;import \"keep.origin\" as keep;print(math.twice(21)+keep.number());").unwrap();
    let request = tree.request();
    assert_eq!(
        request.expected_sources["keep.origin"],
        request.reviewed_sources["keep.origin"]
    );
    crash(&tree, &request, "truncate");
    let independent = "fn number()->Int{return 9;}";
    fs::write(tree.0.join("keep.origin"), independent).unwrap();
    let inspection = transaction::inspect(&tree.0).unwrap();
    assert_eq!(
        transaction::recover(&tree.0, &inspection.suggested_recovery)
            .unwrap_err()
            .diagnostic
            .code,
        "E0825"
    );
    assert_eq!(
        fs::read_to_string(tree.0.join("keep.origin")).unwrap(),
        independent
    );
    assert!(tree.0.join(".origin-edit/journal.json").exists());
    fs::write(
        tree.0.join("keep.origin"),
        &request.expected_sources["keep.origin"],
    )
    .unwrap();
    transaction::recover(
        &tree.0,
        &transaction::inspect(&tree.0).unwrap().suggested_recovery,
    )
    .unwrap();
}

#[test]
fn interrupted_cleanup_keeps_primary_error_and_discloses_pending_recovery() {
    let tree = Tree::new();
    tree.sources();
    let request = tree.request();
    let error = transaction::apply_observed(&tree.0, &request, |event| {
        if matches!(event, Event::AfterChunk { .. }) {
            fs::write(tree.0.join(".origin-edit/foreign.txt"), "preserve").unwrap();
            return Err("primary failure".into());
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.diagnostic.message, "primary failure");
    assert!(error.diagnostic.help.as_ref().unwrap().contains("pending"));
    for (path, source) in &request.expected_sources {
        assert_eq!(fs::read_to_string(tree.0.join(path)).unwrap(), *source);
    }
    assert_eq!(
        fs::read_to_string(tree.0.join(".origin-edit/foreign.txt")).unwrap(),
        "preserve"
    );
    fs::remove_file(tree.0.join(".origin-edit/foreign.txt")).unwrap();
    transaction::recover(
        &tree.0,
        &transaction::inspect(&tree.0).unwrap().suggested_recovery,
    )
    .unwrap();
}

#[test]
fn overlapping_parent_and_child_roots_cannot_stack_pending_transactions() {
    for mode in ["prepare", "commit"] {
        let tree = Tree::new();
        tree.sources();
        let request = tree.request();
        let child = tree.0.join("child");
        fs::create_dir(&child).unwrap();
        for (path, source) in &request.expected_sources {
            fs::write(child.join(path), source).unwrap();
        }
        fs::write(
            child.join("request.json"),
            serde_json::to_vec(&request).unwrap(),
        )
        .unwrap();
        let process = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "transaction_crash_child", "--nocapture"])
            .env("ORIGIN_TRANSACTION_CHILD_ROOT", &child)
            .env("ORIGIN_TRANSACTION_CHILD_MODE", mode)
            .output()
            .unwrap();
        assert_eq!(process.status.code(), Some(73), "{process:?}");
        let child_sources = if mode == "commit" {
            &request.reviewed_sources
        } else {
            &request.expected_sources
        };
        let expected: std::collections::BTreeMap<String, String> = child_sources
            .iter()
            .map(|(p, s)| (format!("child/{p}"), s.clone()))
            .collect();
        let compilation = project::compile_project("child/main.origin", &expected).unwrap();
        let name = if mode == "commit" { "doubled" } else { "twice" };
        let symbol_id = compilation.modules()["child/lib.origin"]
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap()
            .id
            .clone();
        let rename = project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: expected.clone(),
            symbol_id: symbol_id.clone(),
            new_name: "parentRename".into(),
        };
        let preview = project::rename(&compilation, &rename).unwrap();
        let parent_request = ApplyRequest {
            schema_version: protocol::APPLY_SCHEMA.into(),
            compiler_version: env!("CARGO_PKG_VERSION").into(),
            entry: "child/main.origin".into(),
            expected_sources: expected,
            symbol_id,
            new_name: rename.new_name,
            reviewed_sources: preview.new_sources,
        };
        assert_eq!(
            transaction::apply(&tree.0, &parent_request)
                .unwrap_err()
                .diagnostic
                .code,
            "E0820"
        );
        assert!(!tree.0.join(".origin-edit").exists());
        let inspection = transaction::inspect(&child).unwrap();
        transaction::recover(&child, &inspection.suggested_recovery).unwrap();
        transaction::apply(&tree.0, &parent_request).unwrap();
        assert_eq!(
            project::load(child.join("main.origin"))
                .unwrap()
                .run()
                .unwrap(),
            ["42"]
        );
    }
}

#[cfg(unix)]
#[test]
fn nonregular_source_and_coordinator_never_block_on_fifo_open() {
    let tree = Tree::new();
    let path = tree.0.join("main.origin");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(transaction::read_source(&path).unwrap_err().code, "E0900");
    fs::remove_file(&path).unwrap();
    tree.sources();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(tree.0.join(".origin-edit.lock"))
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(transaction::read_source(&path).unwrap_err().code, "E0820");
}

#[test]
fn process_exit_mid_unicode_scalar_is_recovered_as_exact_raw_bytes() {
    for action in [Action::Rollback, Action::Complete] {
        let tree = Tree::new();
        tree.sources();
        let source = format!(
            "//{}🧪\nfn twice(n:Int)->Int{{return n*2;}}",
            "a".repeat(4093)
        );
        fs::write(tree.0.join("lib.origin"), source).unwrap();
        let request = tree.request();
        crash(&tree, &request, "chunk");
        let bytes = fs::read(tree.0.join("lib.origin")).unwrap();
        assert_eq!(bytes.len(), 4096);
        assert!(std::str::from_utf8(&bytes).is_err());
        assert_eq!(
            transaction::read_source(tree.0.join("lib.origin"))
                .unwrap_err()
                .code,
            "E0820"
        );
        let inspection = transaction::inspect(&tree.0).unwrap();
        assert_eq!(inspection.current_hex["lib.origin"].len(), bytes.len() * 2);
        let mut recovery = inspection.suggested_recovery;
        recovery.action = action;
        let report = transaction::recover(&tree.0, &recovery).unwrap().unwrap();
        for (path, expected) in &report.sources {
            assert_eq!(fs::read(tree.0.join(path)).unwrap(), expected.as_bytes());
        }
        assert_eq!(
            project::load(tree.0.join("main.origin"))
                .unwrap()
                .run()
                .unwrap(),
            ["42"]
        );
    }
}
