use origin_lang::{
    host_io::{IoError, IoHost, IoLimits, IoOutcome},
    project::{self, ProjectCompilation, ProjectRenameRequest},
    protocol, stdlib,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Workspace {
    root: PathBuf,
}
impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/io-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }
    fn host(&self) -> IoHost {
        IoHost::new(Some(&self.root), Some(&self.root)).unwrap()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let parent =
            fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/io-tests"))
                .unwrap();
        assert!(self.root.starts_with(&parent) && self.root != parent);
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn compile(source: &str) -> ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap()
}

#[test]
fn bundled_source_has_real_typed_declarations_and_host_private_contracts() {
    let p = compile(
        "import \"std:io\" as io; let result=io.read_text(\"file.txt\"); match result {io.ReadResult::Ok{text:t}=>{print(t);} io.ReadResult::Err{error:e}=>{print(e);}}",
    );
    assert_eq!(p.modules().len(), 2);
    assert_eq!(p.sources()[stdlib::IO_KEY], stdlib::IO_SOURCE);
    assert_eq!(p.run().unwrap(), ["AuthorityDenied{}"]);
    let std = &p.modules()[stdlib::IO_KEY];
    for name in [
        "Error",
        "ReadResult",
        "WriteResult",
        "read_text",
        "write_text_new",
    ] {
        let symbol = std
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        assert_eq!(
            &stdlib::IO_SOURCE[symbol.declaration.start..symbol.declaration.end],
            name
        );
    }
    assert!(
        std.semantic()
            .symbols
            .iter()
            .any(|s| s.name == "_origin_io_read")
    );
    assert!(
        !p.modules()["main.origin"]
            .semantic()
            .symbols
            .iter()
            .any(|s| s.name == "_origin_io_read")
    );
    assert!(p.modules()["main.origin"].semantic().expressions.iter().any(|e| matches!(&e.ty, origin_lang::syntax::Type::Enum { id, .. } if id.starts_with("std:io#s"))));
}

#[test]
fn host_grants_allow_unicode_reads_and_exclusive_new_writes() {
    let w = Workspace::new();
    fs::create_dir(w.root.join("data")).unwrap();
    fs::write(w.root.join("data/বাংলা😀.txt"), "hello\r\nবাংলা😀\n").unwrap();
    let p = compile(
        "import \"std:io\" as io; match io.read_text(\"data/বাংলা😀.txt\") {io.ReadResult::Ok{text:t}=>{match io.write_text_new(\"report.txt\",t){io.WriteResult::Ok{bytes:n}=>{print(n);}io.WriteResult::Err{error:e,created:_,bytes:_}=>{print(e);}}}io.ReadResult::Err{error:e}=>{print(e);}}",
    );
    let mut host = w.host();
    assert_eq!(p.run_with_io(&mut host).unwrap(), ["27"]);
    assert_eq!(
        fs::read(w.root.join("report.txt")).unwrap(),
        "hello\r\nবাংলা😀\n".as_bytes()
    );
    assert_eq!(host.report().attempted_operations, 2);
    assert_eq!(host.report().bytes_read, 27);
    assert_eq!(host.report().bytes_written, 27);
    assert!(host.report().events[1].created);
    assert_eq!(
        host.write_text_new("report.txt", "replacement"),
        Err(IoError::AlreadyExists.into())
    );
    assert_eq!(
        fs::read(w.root.join("report.txt")).unwrap(),
        "hello\r\nবাংলা😀\n".as_bytes()
    );
    assert!(!host.report().events[2].created);
}

#[test]
fn authority_is_separate_for_read_and_create_and_not_inherited_from_project_root() {
    let w = Workspace::new();
    fs::write(w.root.join("input.txt"), "x").unwrap();
    let mut denied = IoHost::default();
    assert_eq!(denied.read_text("input.txt"), Err(IoError::AuthorityDenied));
    assert_eq!(
        denied.write_text_new("out.txt", "x"),
        Err(IoError::AuthorityDenied.into())
    );
    let mut read = IoHost::new(Some(&w.root), None).unwrap();
    assert_eq!(read.read_text("input.txt").unwrap(), "x");
    assert_eq!(
        read.write_text_new("out.txt", "x"),
        Err(IoError::AuthorityDenied.into())
    );
    let mut create = IoHost::new(None, Some(&w.root)).unwrap();
    assert_eq!(create.read_text("input.txt"), Err(IoError::AuthorityDenied));
    assert_eq!(create.write_text_new("out.txt", "x"), Ok(1));
    assert!(IoHost::new(Some(&w.root.join("absent")), None).is_err());
    assert!(IoHost::new(Some(&w.root.join("input.txt")), None).is_err());
}

#[test]
fn programs_can_handle_write_failure_creation_state_and_byte_count() {
    let w = Workspace::new();
    let p = compile(
        r#"import "std:io" as io;
        fn show(result:io.WriteResult) {
            match result {
                io.WriteResult::Ok{bytes:n}=>{print(n);}
                io.WriteResult::Err{error:e,created:c,bytes:n}=>{
                    print(e); print(c); print(n);
                }
            }
        }
        show(io.write_text_new("new.txt","abc"));
        show(io.write_text_new("new.txt","replacement"));"#,
    );
    assert_eq!(
        p.run().unwrap(),
        [
            "AuthorityDenied{}",
            "false",
            "0",
            "AuthorityDenied{}",
            "false",
            "0"
        ]
    );
    assert!(!w.root.join("new.txt").exists());
    let mut host = w.host();
    assert_eq!(
        p.run_with_io(&mut host).unwrap(),
        ["3", "AlreadyExists{}", "false", "0"]
    );
    assert_eq!(fs::read(w.root.join("new.txt")).unwrap(), b"abc");
    assert_eq!(host.report().bytes_written, 3);
    assert_eq!(host.report().events[1].transferred_bytes, 0);
    assert!(!host.report().events[1].created);
}

#[test]
fn invalid_portable_paths_are_rejected_before_filesystem_access() {
    let w = Workspace::new();
    let mut host = w.host();
    for path in [
        "", "/x", "../x", "a/../x", "./x", "a//x", "x/", "a\\b", "C:/x", "x:stream", "con",
        "NUL.txt", "COM1.log", "LPT³", "a.", "a ", "a\0b", "a\nb", "a?b", "a*b", "a|b", "a<b",
        "a\"b",
    ] {
        assert_eq!(host.read_text(path), Err(IoError::InvalidPath), "{path:?}");
        assert_eq!(
            host.write_text_new(path, "x"),
            Err(IoError::InvalidPath.into()),
            "{path:?}"
        );
    }
    assert!(fs::read_dir(&w.root).unwrap().next().is_none());
    let long = "😀".repeat(2000);
    assert_eq!(host.read_text(&long), Err(IoError::InvalidPath));
    let event = host.report().events.last().unwrap();
    assert!(event.path_truncated);
    assert!(event.path.len() <= 4096);
    assert_eq!(event.path_bytes, long.len() as u64);
}

#[test]
fn ordinary_io_failures_are_values_and_do_not_prevent_later_operations() {
    let w = Workspace::new();
    fs::write(w.root.join("invalid.txt"), [0xff, 0xfe]).unwrap();
    fs::create_dir(w.root.join("folder")).unwrap();
    fs::write(w.root.join("big"), vec![b'x'; 1_048_577]).unwrap();
    let mut host = w.host();
    assert_eq!(host.read_text("missing"), Err(IoError::NotFound));
    assert_eq!(host.read_text("invalid.txt"), Err(IoError::InvalidUtf8));
    assert_eq!(host.read_text("folder"), Err(IoError::InvalidPath));
    assert_eq!(host.read_text("big"), Err(IoError::TooLarge));
    assert_eq!(
        host.write_text_new("missing/new", "x"),
        Err(IoError::NotFound.into())
    );
    // Windows can classify an existing directory as PermissionDenied; both
    // are typed failures and neither may modify that directory.
    assert!(matches!(
        host.write_text_new("folder", "x").unwrap_err().error,
        IoError::AlreadyExists | IoError::PermissionDenied
    ));
    assert_eq!(host.write_text_new("new", "valid"), Ok(5));
    assert_eq!(host.read_text("new"), Ok("valid".into()));
    assert_eq!(host.report().bytes_read, 7);
    assert_eq!(host.report().bytes_written, 5);
}

#[test]
fn file_byte_and_operation_budgets_are_checked_without_unbounded_ledger_growth() {
    let w = Workspace::new();
    fs::write(w.root.join("three"), "abc").unwrap();
    let limits = IoLimits {
        operations: 4,
        authority_operations: 256,
        resources: 32,
        file_bytes: 3,
        read_bytes: 3,
        write_bytes: 3,
    };
    let mut host = IoHost::with_limits(Some(&w.root), Some(&w.root), limits).unwrap();
    assert_eq!(host.read_text("three"), Ok("abc".into()));
    assert_eq!(host.read_text("three"), Err(IoError::LimitReached));
    assert_eq!(
        host.write_text_new("four", "abcd"),
        Err(IoError::TooLarge.into())
    );
    assert_eq!(host.write_text_new("three-new", "abc"), Ok(3));
    for _ in 0..1000 {
        assert_eq!(
            host.write_text_new("no-file", "x"),
            Err(IoError::LimitReached.into())
        );
    }
    assert_eq!(host.report().events.len(), 4);
    assert_eq!(host.report().attempted_operations, 1004);
    assert_eq!(host.report().unrecorded_limit_rejections, 1000);
    assert!(!w.root.join("four").exists());
    assert!(!w.root.join("no-file").exists());
    assert!(
        IoHost::with_limits(
            None,
            None,
            IoLimits {
                operations: 257,
                ..IoLimits::default()
            }
        )
        .is_err()
    );
}

#[test]
fn physical_writes_and_audit_survive_a_later_runtime_trap() {
    let w = Workspace::new();
    let p = compile(
        "import \"std:io\" as io; print(\"buffered output\"); match io.write_text_new(\"out.txt\",\"committed bytes\"){io.WriteResult::Ok{bytes:n}=>{assert(n==15);}io.WriteResult::Err{error:e,created:_,bytes:_}=>{print(e);}} assert(false);",
    );
    let mut host = w.host();
    let error = p.run_with_io(&mut host).unwrap_err();
    assert_eq!(error.path, "main.origin");
    assert_eq!(error.diagnostic.code, "E0316");
    assert_eq!(
        fs::read_to_string(w.root.join("out.txt")).unwrap(),
        "committed bytes"
    );
    assert_eq!(host.report().bytes_written, 15);
    assert!(host.report().events[0].created);
    assert_eq!(host.report().events[0].outcome, IoOutcome::Ok);
}

#[test]
fn users_cannot_shadow_override_rename_or_directly_invoke_host_intrinsics() {
    for source in [
        "_origin_io_read(\"x\");",
        "import \"std:io\" as io; io._origin_io_read(\"x\");",
        "fn _origin_io_read(path:Text)->Text{return path;}",
    ] {
        assert!(
            project::compile_project(
                "main.origin",
                &BTreeMap::from([("main.origin".into(), source.into())])
            )
            .is_err()
        );
    }
    let mut sources = BTreeMap::from([
        ("main.origin".into(), "import \"std:io\" as io;".into()),
        (
            stdlib::IO_KEY.into(),
            "fn read_text()->Int{return 1;}".into(),
        ),
    ]);
    assert_eq!(
        project::compile_project("main.origin", &sources)
            .unwrap_err()
            .diagnostic
            .code,
        "E0508"
    );
    sources.insert(stdlib::IO_KEY.into(), stdlib::IO_SOURCE.into());
    let p = project::compile_project("main.origin", &sources).unwrap();
    let symbol = p.modules()[stdlib::IO_KEY]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "read_text")
        .unwrap();
    assert_eq!(
        project::rename(
            &p,
            &ProjectRenameRequest {
                schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                expected_sources: p.sources(),
                symbol_id: symbol.id.clone(),
                new_name: "changed".into()
            }
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0403"
    );
    assert!(project::compile_project(stdlib::IO_KEY, &sources).is_err());
    let w = Workspace::new();
    assert_eq!(
        project::load_with_overlays(
            &w.root,
            "main.origin",
            &BTreeMap::from([(stdlib::IO_KEY.into(), "".into())])
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0508"
    );
}

#[test]
fn byte_budget_failures_do_not_create_files_and_empty_files_are_valid() {
    let w = Workspace::new();
    fs::write(w.root.join("input"), "abcd").unwrap();
    let mut host = IoHost::with_limits(
        Some(&w.root),
        Some(&w.root),
        IoLimits {
            read_bytes: 3,
            write_bytes: 3,
            ..IoLimits::default()
        },
    )
    .unwrap();
    assert_eq!(host.read_text("input"), Err(IoError::LimitReached));
    assert_eq!(host.report().bytes_read, 0);
    assert_eq!(host.write_text_new("first", "abc"), Ok(3));
    assert_eq!(
        host.write_text_new("second", "x"),
        Err(IoError::LimitReached.into())
    );
    assert!(!w.root.join("second").exists());
    assert_eq!(host.write_text_new("empty", ""), Ok(0));
    assert_eq!(host.read_text("empty"), Ok("".into()));
    assert_eq!(host.report().bytes_written, 3);
    let mut zero = IoHost::with_limits(
        Some(&w.root),
        Some(&w.root),
        IoLimits {
            operations: 0,
            ..IoLimits::default()
        },
    )
    .unwrap();
    assert_eq!(zero.read_text("empty"), Err(IoError::LimitReached));
    assert!(zero.report().events.is_empty());
}

#[test]
fn nominal_results_cross_user_modules_and_local_rename_leaves_stdlib_exact() {
    let w = Workspace::new();
    fs::write(w.root.join("input"), "42").unwrap();
    let sources = BTreeMap::from([
        ("main.origin".into(), "import \"worker.origin\" as worker; import \"std:io\" as io; match worker.load(){io.ReadResult::Ok{text:t}=>{print(t);}io.ReadResult::Err{error:e}=>{print(e);}}".into()),
        ("worker.origin".into(), "import \"std:io\" as storage; fn load()->storage.ReadResult{return storage.read_text(\"input\");}".into()),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    assert_eq!(p.modules().len(), 3);
    assert_eq!(p.run_with_io(&mut w.host()).unwrap(), ["42"]);
    let id = p.modules()["worker.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "load")
        .unwrap()
        .id
        .clone();
    let preview = project::rename(
        &p,
        &ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: id,
            new_name: "read_number".into(),
        },
    )
    .unwrap();
    assert_eq!(preview.new_sources[stdlib::IO_KEY], stdlib::IO_SOURCE);
    assert!(preview.edits.iter().all(|e| e.path != stdlib::IO_KEY));
    let after = project::compile_project("main.origin", &preview.new_sources).unwrap();
    assert_eq!(after.run_with_io(&mut w.host()).unwrap(), ["42"]);
}

#[test]
fn every_io_error_variant_is_available_to_exhaustive_source_patterns() {
    let w = Workspace::new();
    let p = compile(
        "import \"std:io\" as io; fn label(e:io.Error)->Int{match e {io.Error::AuthorityDenied=>{return 1;}io.Error::InvalidPath=>{return 2;}io.Error::NotFound=>{return 3;}io.Error::AlreadyExists=>{return 4;}io.Error::PermissionDenied=>{return 5;}io.Error::InvalidUtf8=>{return 6;}io.Error::TooLarge=>{return 7;}io.Error::LimitReached=>{return 8;}io.Error::System{code:c}=>{return c;}}} match io.read_text(\"missing\"){io.ReadResult::Ok{text:_}=>{assert(false);}io.ReadResult::Err{error:e}=>{print(label(e));}} print(label(io.Error::System(code:99))); print(\"continued\");",
    );
    assert_eq!(
        p.run_with_io(&mut w.host()).unwrap(),
        ["3", "99", "continued"]
    );
}

#[test]
fn cli_preserves_effect_report_after_runtime_failure_and_validates_grants() {
    let w = Workspace::new();
    let entry = w.root.join("main.origin");
    fs::write(&entry, "import \"std:io\" as io; io.write_text_new(\"created.txt\",\"payload\"); print(\"buffered\"); assert(false);").unwrap();
    let call = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_origin"))
            .arg("project-run")
            .arg(&entry)
            .args(args)
            .output()
            .unwrap()
    };
    let denied = call(&["--json"]);
    assert_eq!(denied.status.code(), Some(1));
    assert!(!w.root.join("created.txt").exists());
    let value: serde_json::Value = serde_json::from_slice(&denied.stdout).unwrap();
    assert_eq!(
        value["io"]["events"][0]["outcome"]["error"]["kind"],
        "authority_denied"
    );
    let granted = call(&["--allow-create", w.root.to_str().unwrap(), "--json"]);
    assert_eq!(granted.status.code(), Some(1));
    assert!(granted.stderr.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&granted.stdout).unwrap();
    assert_eq!(value["diagnostics"][0]["code"], "E0316");
    assert_eq!(value["io"]["bytes_written"], 7);
    assert_eq!(value["io"]["events"][0]["created"], true);
    assert!(value.get("output").is_none());
    assert_eq!(
        fs::read_to_string(w.root.join("created.txt")).unwrap(),
        "payload"
    );
    assert_eq!(call(&["--allow-create"]).status.code(), Some(2));
    assert_eq!(
        call(&["--allow-read", "x", "--allow-read", "y"])
            .status
            .code(),
        Some(2)
    );
    let invalid = call(&[
        "--allow-create",
        w.root.join("absent").to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&invalid.stdout).unwrap()["diagnostics"][0]["code"],
        "E0902"
    );
    fs::write(
        &entry,
        "import \"std:io\" as io; io.write_text_new(\"human.txt\",\"x\"); assert(false);",
    )
    .unwrap();
    let human = call(&["--allow-create", w.root.to_str().unwrap()]);
    assert_eq!(human.status.code(), Some(1));
    assert!(human.stdout.is_empty());
    assert!(
        String::from_utf8(human.stderr)
            .unwrap()
            .contains("I/O created \"human.txt\": 1 bytes")
    );
}

#[cfg(unix)]
#[test]
fn canonical_roots_reject_external_symlinks_and_new_writes_refuse_final_symlinks() {
    use std::os::unix::fs::symlink;
    let w = Workspace::new();
    let outside = Workspace::new();
    fs::write(outside.root.join("secret"), "outside").unwrap();
    fs::create_dir(w.root.join("inside")).unwrap();
    fs::write(w.root.join("inside/data"), "inside").unwrap();
    symlink(&outside.root, w.root.join("escape")).unwrap();
    symlink(w.root.join("inside"), w.root.join("alias")).unwrap();
    symlink(outside.root.join("secret"), w.root.join("link")).unwrap();
    let mut host = w.host();
    assert_eq!(
        host.read_text("escape/secret"),
        Err(IoError::AuthorityDenied)
    );
    assert_eq!(
        host.write_text_new("escape/new", "x"),
        Err(IoError::AuthorityDenied.into())
    );
    assert_eq!(host.read_text("alias/data"), Ok("inside".into()));
    assert_eq!(
        host.write_text_new("link", "x"),
        Err(IoError::AlreadyExists.into())
    );
    assert_eq!(
        fs::read_to_string(outside.root.join("secret")).unwrap(),
        "outside"
    );
}

#[test]
fn generated_real_file_batches_match_independent_host_totals() {
    let w = Workspace::new();
    let sources = BTreeMap::from([
        (
            "main.origin".into(),
            include_str!("../examples/errors/file_main.origin").into(),
        ),
        (
            "numbers.origin".into(),
            include_str!("../examples/errors/numbers.origin").into(),
        ),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    for n in -32..32 {
        let root = w.root.join(format!("batch-{n}"));
        fs::create_dir(&root).unwrap();
        let input = format!("{n}\r\n{}\nnope\n9223372036854775808\n{}\n\n", n * 2, -n);
        fs::write(root.join("numbers.txt"), &input).unwrap();
        let expected = format!("accepted=3; rejected=2; sum={}\n", n * 2);
        let mut host = IoHost::new(Some(&root), Some(&root)).unwrap();
        assert_eq!(
            p.run_with_io(&mut host).unwrap(),
            [
                expected.trim().to_string(),
                format!("created report.txt: {} bytes", expected.len())
            ]
        );
        assert_eq!(
            fs::read_to_string(root.join("report.txt")).unwrap(),
            expected
        );
        assert_eq!(host.report().bytes_read, input.len() as u64);
        assert_eq!(host.report().bytes_written, expected.len() as u64);
    }
}

#[test]
fn public_io_contracts_check_arguments_and_prior_wire_requests_are_rejected() {
    for (body, expected) in [
        ("io.read_text();", "E0208"),
        ("io.read_text(1);", "E0203"),
        ("io.write_text_new(\"x\");", "E0208"),
        ("io.write_text_new(\"x\",false);", "E0203"),
    ] {
        let source = format!("import \"std:io\" as io; {body}");
        let error = project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), source)]),
        )
        .unwrap_err();
        assert_eq!(error.diagnostic.code, expected);
    }
    let p = compile("let value=1;");
    let symbol = p.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "value")
        .unwrap();
    let error = project::rename(
        &p,
        &ProjectRenameRequest {
            schema_version: "origin.project-rename/0.4".into(),
            expected_sources: p.sources(),
            symbol_id: symbol.id.clone(),
            new_name: "next".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error.diagnostic.code, "E0400");
    let c = origin_lang::compile("let value=1;").unwrap();
    let error = origin_lang::edit::rename(
        &c,
        &origin_lang::edit::RenameRequest {
            schema_version: "origin.rename/0.7".into(),
            expected_source: c.source().into(),
            symbol_id: "s4".into(),
            new_name: "next".into(),
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "E0400");
}
