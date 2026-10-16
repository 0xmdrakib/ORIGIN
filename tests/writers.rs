use origin_lang::{
    host_io::{CloseReason, IoError, IoHost, IoLimits, ResourceOperation, WriteStatus},
    project, protocol,
    semantic::SymbolKind,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
const IMPORT: &str =
    r#"import "std:fs" as fs;import "std:io" as io;import "std:result" as result;"#;
struct Workspace {
    root: PathBuf,
}
impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/writer-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("input.txt"), b"read").unwrap();
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }
    fn host(&self) -> IoHost {
        IoHost::new_explicit(Some(&self.root), Some(&self.root)).unwrap()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/writer-tests"),
        )
        .unwrap();
        assert!(self.root.starts_with(&parent) && self.root != parent);
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn checked(s: &str) -> project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), s.into())]),
    )
    .unwrap()
}
fn program(body: &str) -> String {
    format!(
        r#"{IMPORT}fn emit(root:fs.CreateDir)->result.Result<Int,fs.WriteError>{{using file=fs.open_write_new(root,"output.txt"){{{body}}}else error{{return result.err(error);}}}}
match fs.create_root(){{result.Result::Ok{{value:root}}=>{{match emit(root){{result.Result::Ok{{value:n}}=>{{print(n);}}result.Result::Err{{error:e}}=>{{print(e.created);print(e.bytes);print(e.error);}}}}}}result.Result::Err{{error:e}}=>{{print(e);}}}}"#
    )
}
fn closed(host: &IoHost, count: u32) {
    assert_eq!(host.report().resources.live_handles, 0);
    assert_eq!(host.report().resources.opened_handles, count);
    assert_eq!(host.report().resources.closed_handles, count);
}
#[test]
fn native_writer_counts_utf8_chunks_and_finalization_then_rejects_more_writes() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.create_authority().unwrap();
    let f = host.open_write_new(&root, "output.txt").unwrap();
    assert_eq!(host.write_text(&f, "বাংলা"), Ok(15));
    assert_eq!(host.write_text(&f, "😀"), Ok(4));
    assert_eq!(host.finish_write(&f), Ok(19));
    let e = host.write_text(&f, "extra").unwrap_err();
    assert_eq!(e.error, IoError::AuthorityDenied);
    assert!(e.created);
    assert_eq!(e.bytes, 19);
    let c = host.close_write(&f, CloseReason::Explicit, true).unwrap();
    assert!(!c.missing_finish);
    assert_eq!(c.finalization.status, WriteStatus::Finished);
    closed(&host, 1);
    assert_eq!(
        fs::read(w.root.join("output.txt")).unwrap(),
        "বাংলা😀".as_bytes()
    );
}
#[test]
fn native_limits_keep_prefix_and_allow_recovery_before_finish() {
    let w = Workspace::new();
    let mut host = IoHost::with_explicit_limits(
        None,
        Some(&w.root),
        IoLimits {
            file_bytes: 4,
            write_bytes: 4,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.create_authority().unwrap();
    let f = host.open_write_new(&root, "output.txt").unwrap();
    host.write_text(&f, "abc").unwrap();
    let e = host.write_text(&f, "de").unwrap_err();
    assert_eq!(e.error, IoError::TooLarge);
    assert!(e.created);
    assert_eq!(e.bytes, 3);
    assert_eq!(host.write_text(&f, "d"), Ok(1));
    assert_eq!(host.finish_write(&f), Ok(4));
    host.close_write(&f, CloseReason::Explicit, true).unwrap();
    closed(&host, 1);
}
#[test]
fn reader_and_writer_share_one_limit_and_distinct_monotonic_identity() {
    let w = Workspace::new();
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        Some(&w.root),
        IoLimits {
            resources: 1,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let read = host.read_authority().unwrap();
    let create = host.create_authority().unwrap();
    let r = host.open_read(&read, "input.txt").unwrap();
    assert_eq!(
        host.open_write_new(&create, "output.txt")
            .unwrap_err()
            .error,
        IoError::LimitReached
    );
    assert!(!w.root.join("output.txt").exists());
    host.close_read(&r, CloseReason::Explicit);
    let f = host.open_write_new(&create, "output.txt").unwrap();
    host.finish_write(&f).unwrap();
    host.close_write(&f, CloseReason::Explicit, true).unwrap();
    let ids: Vec<_> = host
        .report()
        .resources
        .events
        .iter()
        .filter(|e| e.reason.is_none())
        .map(|e| e.resource)
        .collect();
    assert_eq!(ids, [1, 2]);
    closed(&host, 2);
    assert_eq!(host.report().resources.peak_handles, 1);
}
#[test]
fn exclusive_create_preserves_existing_data_and_wrong_root_kind_is_denied() {
    let w = Workspace::new();
    fs::write(w.root.join("output.txt"), b"original").unwrap();
    let mut host = w.host();
    let read = host.read_authority().unwrap();
    assert_eq!(
        host.open_write_new(&read, "wrong").unwrap_err().error,
        IoError::AuthorityDenied
    );
    let root = host.create_authority().unwrap();
    let e = host.open_write_new(&root, "output.txt").unwrap_err();
    assert_eq!(e.error, IoError::AlreadyExists);
    assert!(!e.created);
    assert_eq!(e.bytes, 0);
    closed(&host, 0);
    assert_eq!(fs::read(w.root.join("output.txt")).unwrap(), b"original");
}
#[test]
fn foreign_revoked_and_exhausted_writer_operations_preserve_creation_state() {
    let w = Workspace::new();
    let mut host = IoHost::with_explicit_limits(
        None,
        Some(&w.root),
        IoLimits {
            operations: 2,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.create_authority().unwrap();
    let f = host.open_write_new(&root, "output.txt").unwrap();
    let mut foreign = w.host();
    let e = foreign.write_text(&f, "x").unwrap_err();
    assert!(!e.created);
    assert_eq!(e.bytes, 0);
    assert!(
        foreign
            .close_write(&f, CloseReason::Explicit, false)
            .is_none()
    );
    host.write_text(&f, "abc").unwrap();
    let e = host.finish_write(&f).unwrap_err();
    assert_eq!(e.error, IoError::LimitReached);
    assert!(e.created);
    assert_eq!(e.bytes, 3);
    host.revoke_authorities();
    let c = host.close_write(&f, CloseReason::Propagate, false).unwrap();
    assert_eq!(c.finalization.status, WriteStatus::Aborted);
    assert_eq!(c.finalization.bytes, 3);
    closed(&host, 1);
}
#[test]
fn source_writer_owns_finish_but_helpers_can_borrow_chunk_writes() {
    let w = Workspace::new();
    let s = program(
        r#"let one=chunk(file,"ab")?;let two=chunk(file,"😀")?;let total=fs.finish(file)?;return result.ok(total);"#,
    ) + r#"fn chunk(file:fs.WriteFile,text:Text)->result.Result<Int,fs.WriteError>{return fs.write_text(file,text);}"#;
    let mut host = w.host();
    assert_eq!(checked(&s).run_with_io(&mut host).unwrap(), ["6"]);
    closed(&host, 1);
    assert_eq!(host.report().resources.finished_writers, 1);
    assert_eq!(
        fs::read(w.root.join("output.txt")).unwrap(),
        "ab😀".as_bytes()
    );
}
#[test]
fn successful_return_without_finish_closes_then_reports_missing_finalization() {
    let w = Workspace::new();
    let s = program(r#"fs.write_text(file,"partial")?;return result.ok(7);"#);
    let mut host = w.host();
    let e = checked(&s).run_with_io(&mut host).unwrap_err();
    assert_eq!(e.diagnostic.code, "E0280");
    closed(&host, 1);
    assert_eq!(host.report().resources.aborted_writers, 1);
    assert_eq!(fs::read(w.root.join("output.txt")).unwrap(), b"partial");
    assert_eq!(
        host.report().resources.events.last().unwrap().reason,
        Some(CloseReason::Trap)
    );
}
#[test]
fn canonical_error_return_and_propagation_abort_without_replacing_error() {
    let w = Workspace::new();
    let s = program(
        r#"fs.write_text(file,"prefix")?;return result.err(fs.WriteError(error:io.Error::InvalidPath(),created:true,bytes:6));"#,
    );
    let mut host = w.host();
    assert_eq!(
        checked(&s).run_with_io(&mut host).unwrap(),
        ["true", "6", "InvalidPath{}"]
    );
    closed(&host, 1);
    assert_eq!(host.report().resources.aborted_writers, 1);
    assert_eq!(
        host.report().resources.events.last().unwrap().reason,
        Some(CloseReason::Return)
    );
}
#[test]
fn trap_and_fuel_failure_abort_without_attempting_sync() {
    let w = Workspace::new();
    for (n, body) in ["assert(false);", "while true{}"].iter().enumerate() {
        let s = program(&format!(
            r#"fs.write_text(file,"prefix")?;{body}return result.ok(1);"#
        ))
        .replace("output.txt", &format!("output-{n}.txt"));
        let mut host = w.host();
        let e = checked(&s).run_with_io(&mut host).unwrap_err();
        assert_ne!(e.diagnostic.code, "E0280");
        closed(&host, 1);
        assert_eq!(host.report().resources.aborted_writers, 1);
        assert!(
            !host
                .report()
                .events
                .iter()
                .any(|e| e.operation == origin_lang::host_io::IoOperation::FinishWrite)
        );
    }
}
#[test]
fn missing_finish_on_loop_break_and_continue_cannot_silently_abandon_writer() {
    let w = Workspace::new();
    for (n, exit) in ["break;", "continue;"].iter().enumerate() {
        let s = format!(
            r#"{IMPORT}match fs.create_root(){{result.Result::Ok{{value:root}}=>{{while true{{using file=fs.open_write_new(root,"loop-{n}.txt"){{{exit}}}else e{{assert(false);}}}}}}result.Result::Err{{error:_}}=>{{assert(false);}}}}"#
        );
        let mut host = w.host();
        assert_eq!(
            checked(&s)
                .run_with_io(&mut host)
                .unwrap_err()
                .diagnostic
                .code,
            "E0280"
        );
        closed(&host, 1);
    }
}
#[test]
fn borrowed_helpers_and_generic_forwarders_cannot_finalize_or_escape_writer() {
    for (source, code) in [
        (
            r#"fn invalid(file:fs.WriteFile)->result.Result<Int,fs.WriteError>{return fs.finish(file);}"#,
            "E0281",
        ),
        (
            r#"fn invalid(file:fs.WriteFile)->fs.WriteFile{return file;}"#,
            "E0271",
        ),
        (
            r#"fn id<T>(x:T)->T{return x;}fn invalid(file:fs.WriteFile){id(file);}"#,
            "E0273",
        ),
        (
            r#"fn invalid(root:fs.CreateDir){let owned=fs.open_write_new(root,"x");}"#,
            "E0270",
        ),
    ] {
        let e = project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), format!("{IMPORT}{source}"))]),
        )
        .unwrap_err();
        assert_eq!(e.diagnostic.code, code, "{}", e.diagnostic.message);
    }
}
#[test]
fn lifetime_metadata_finalizer_flags_and_rename_preserve_writer_protocol() {
    let w = Workspace::new();
    let s = program(r#"fs.write_text(file,"ok")?;return result.ok(fs.finish(file)?);"#);
    let p = checked(&s);
    let m = p.modules()["main.origin"].semantic();
    let binding = m
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::ResourceBinding)
        .unwrap();
    let c = &m.resource_scopes[0];
    assert_eq!(c.protocol, origin_lang::stdlib::ResourceProtocol::Write);
    assert_eq!(c.finalization, "explicit_finish_before_success");
    assert!(
        p.modules()["std:fs"]
            .semantic()
            .symbols
            .iter()
            .any(|s| s.name == "finish" && s.resource_finalizer)
    );
    let preview = project::rename(
        &p,
        &project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: binding.id.clone(),
            new_name: "writer".into(),
        },
    )
    .unwrap();
    let renamed = project::compile_project("main.origin", &preview.new_sources).unwrap();
    let mut host = w.host();
    assert_eq!(renamed.run_with_io(&mut host).unwrap(), ["2"]);
    assert_eq!(p.sources()["main.origin"], s);
    closed(&host, 1);
    assert_eq!(
        host.report().resources.events.last().unwrap().operation,
        ResourceOperation::CloseWrite
    );
}

#[test]
fn source_finish_budget_failure_preserves_typed_prefix_and_aborts_owner() {
    let w = Workspace::new();
    let s = program(r#"fs.write_text(file,"abc")?;return result.ok(fs.finish(file)?);"#);
    let mut host = IoHost::with_explicit_limits(
        None,
        Some(&w.root),
        IoLimits {
            operations: 2,
            ..IoLimits::default()
        },
    )
    .unwrap();
    assert_eq!(
        checked(&s).run_with_io(&mut host).unwrap(),
        ["true", "3", "LimitReached{}"]
    );
    closed(&host, 1);
    assert_eq!(host.report().resources.aborted_writers, 1);
    assert_eq!(
        host.report().resources.events.last().unwrap().reason,
        Some(CloseReason::Propagate)
    );
    assert_eq!(fs::read(w.root.join("output.txt")).unwrap(), b"abc");
}
#[test]
fn native_revocation_denies_finish_without_losing_the_owned_file_state() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.create_authority().unwrap();
    let f = host.open_write_new(&root, "output.txt").unwrap();
    host.write_text(&f, "abc").unwrap();
    host.revoke_authorities();
    let e = host.finish_write(&f).unwrap_err();
    assert_eq!(e.error, IoError::AuthorityDenied);
    assert!(e.created);
    assert_eq!(e.bytes, 3);
    host.close_write(&f, CloseReason::Propagate, false).unwrap();
    closed(&host, 1);
}
