use origin_lang::{
    compile,
    format::format,
    host_io::{IoError, IoHost, IoLimits, IoOutcome, IoPolicy},
    project, protocol,
    semantic::SymbolKind,
    stdlib,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Workspace {
    root: PathBuf,
}
impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/authority-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("inbox")).unwrap();
        fs::create_dir(root.join("outbox")).unwrap();
        fs::write(root.join("inbox/input.txt"), "hello").unwrap();
        fs::write(root.join("outside.txt"), "outside").unwrap();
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
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/authority-tests"),
        )
        .unwrap();
        assert!(self.root.starts_with(&parent) && self.root != parent);
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn checked(source: &str) -> project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap()
}
fn error(source: &str) -> String {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap_err()
    .diagnostic
    .code
}
const IMPORT: &str =
    "import \"std:fs\" as fs; import \"std:result\" as result; import \"std:io\" as io; ";
#[test]
fn explicit_host_rejects_ambient_operations_but_accepts_scoped_authority() {
    let w = Workspace::new();
    let mut host = w.host();
    assert_eq!(host.report().policy, IoPolicy::ExplicitAuthority);
    assert_eq!(
        host.read_text("inbox/input.txt"),
        Err(IoError::AuthorityDenied)
    );
    assert_eq!(
        host.write_text_new("bypass.txt", "x").unwrap_err().error,
        IoError::AuthorityDenied
    );
    let read = host.read_authority().unwrap();
    let read = host.narrow_read(&read, "inbox").unwrap();
    assert_eq!(host.read_text_at(&read, "input.txt").unwrap(), "hello");
    let create = host.create_authority().unwrap();
    let create = host.narrow_create(&create, "outbox").unwrap();
    assert_eq!(
        host.write_text_new_at(&create, "report.txt", "ok").unwrap(),
        2
    );
    assert_eq!(
        fs::read_to_string(w.root.join("outbox/report.txt")).unwrap(),
        "ok"
    );
    assert!(!w.root.join("bypass.txt").exists());
    let sequences: Vec<_> = host
        .report()
        .events
        .iter()
        .map(|e| e.sequence)
        .chain(host.report().authority.events.iter().map(|e| e.sequence))
        .collect();
    let mut unique = sequences.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(sequences.len(), unique.len());
    assert!(host.report().events[2].authority_scope.is_some());
    assert_eq!(host.report().events[0].authority_scope, None);
}
#[test]
fn capabilities_cannot_cross_hosts_kinds_or_revocation_epochs() {
    let w = Workspace::new();
    let mut first = w.host();
    let mut second = w.host();
    let read = first.read_authority().unwrap();
    let copy = read.clone();
    let create = first.create_authority().unwrap();
    assert_eq!(
        second.read_text_at(&read, "inbox/input.txt"),
        Err(IoError::AuthorityDenied)
    );
    assert_eq!(second.report().events[0].authority_scope, None);
    assert_eq!(
        first.read_text_at(&create, "inbox/input.txt"),
        Err(IoError::AuthorityDenied)
    );
    assert_eq!(
        first
            .write_text_new_at(&read, "bad.txt", "x")
            .unwrap_err()
            .error,
        IoError::AuthorityDenied
    );
    first.revoke_authorities();
    assert_eq!(
        first.read_text_at(&copy, "inbox/input.txt"),
        Err(IoError::AuthorityDenied)
    );
    let fresh = first.read_authority().unwrap();
    assert_eq!(
        first.read_text_at(&fresh, "inbox/input.txt").unwrap(),
        "hello"
    );
    assert_eq!(first.report().authority.revocations, 1);
    assert!(!format!("{fresh:?}").contains(&w.root.to_string_lossy().to_string()));
}
#[test]
fn narrowed_scopes_reject_escape_invalid_paths_and_existing_file_overwrite() {
    let w = Workspace::new();
    let mut host = w.host();
    let read = host.read_authority().unwrap();
    let read = host.narrow_read(&read, "inbox").unwrap();
    for path in [
        "../outside.txt",
        "/outside.txt",
        "C:/outside.txt",
        "a\\b",
        "",
        "CON",
    ] {
        assert_eq!(
            host.read_text_at(&read, path),
            Err(IoError::InvalidPath),
            "{path}"
        );
    }
    assert_eq!(
        host.read_text_at(&read, "outside.txt"),
        Err(IoError::NotFound)
    );
    assert_eq!(
        host.narrow_read(&read, "input.txt").unwrap_err(),
        IoError::InvalidPath
    );
    let create = host.create_authority().unwrap();
    let create = host.narrow_create(&create, "outbox").unwrap();
    host.write_text_new_at(&create, "report.txt", "original")
        .unwrap();
    let failure = host
        .write_text_new_at(&create, "report.txt", "replacement")
        .unwrap_err();
    assert_eq!(failure.error, IoError::AlreadyExists);
    assert!(!failure.created);
    assert_eq!(failure.bytes, 0);
    assert_eq!(
        fs::read_to_string(w.root.join("outbox/report.txt")).unwrap(),
        "original"
    );
}
#[test]
fn authority_and_file_budgets_are_separate_shared_and_revocation_still_applies() {
    let w = Workspace::new();
    let limits = IoLimits {
        authority_operations: 2,
        operations: 3,
        ..IoLimits::default()
    };
    let mut host = IoHost::with_explicit_limits(Some(&w.root), None, limits).unwrap();
    let root = host.read_authority().unwrap();
    let cap = host.narrow_read(&root, "inbox").unwrap();
    assert_eq!(host.read_authority().unwrap_err(), IoError::LimitReached);
    assert_eq!(host.read_text_at(&cap, "input.txt").unwrap(), "hello");
    host.revoke_authorities();
    assert_eq!(
        host.read_text_at(&cap, "input.txt"),
        Err(IoError::AuthorityDenied)
    );
    assert_eq!(host.report().authority.events.len(), 2);
    assert_eq!(host.report().authority.unrecorded_limit_rejections, 2);
    assert_eq!(host.report().authority.revocations, 1);
    let fresh = IoHost::with_explicit_limits(
        None,
        None,
        IoLimits {
            authority_operations: 257,
            ..IoLimits::default()
        },
    );
    assert!(fresh.is_err());
}
#[test]
fn opaque_types_have_no_constructors_fields_printing_or_argument_coercions() {
    assert_eq!(
        compile("opaque Token; fn identity(x:Token)->Token{return x;}")
            .unwrap()
            .syntax()
            .program
            .opaques
            .len(),
        1
    );
    assert_eq!(
        compile("opaque Token; let t=Token();").unwrap_err().code,
        "E0260"
    );
    assert_eq!(
        compile("opaque Token; fn inspect(x:Token){print(x);}")
            .unwrap_err()
            .code,
        "E0209"
    );
    assert_eq!(
        error(&format!(
            "{IMPORT} fn inspect(root:fs.ReadDir){{result.discard(fs.write_text_new(root,\"x\",\"x\"));}}"
        )),
        "E0203"
    );
    assert_eq!(
        error(&format!(
            "{IMPORT} fn forge()->fs.ReadDir{{return fs.ReadDir();}}"
        )),
        "E0260"
    );
}
#[test]
fn bootstrap_is_entry_only_even_through_aliases_and_unused_helpers() {
    for source in [
        format!("{IMPORT} fn leak()->result.Result<fs.ReadDir,io.Error>{{return fs.read_root();}}"),
        "import \"std:fs\" as other;fn hidden(){let result=other.create_root();}".to_string(),
    ] {
        assert_eq!(error(&source), "E0261");
    }
    assert_eq!(error(&format!("{IMPORT} _origin_fs_read_root();")), "E0207");
    let p = checked(&format!(
        "{IMPORT} let root=fs.read_root();result.discard(root);"
    ));
    let symbol = p.modules()[stdlib::FS_KEY]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "read_root")
        .unwrap();
    assert!(symbol.entry_only);
    assert_eq!(symbol.kind, SymbolKind::Function);
}
#[test]
fn source_functions_receive_narrowed_read_and_create_values_with_checked_errors() {
    let w = Workspace::new();
    let source = format!(
        "{IMPORT} fn read(root:fs.ReadDir)->result.Result<Text,io.Error>{{let local=fs.read_scope(root,\"inbox\")?;return fs.read_text(local,\"input.txt\");}} fn write(root:fs.CreateDir,text:Text)->result.Result<Int,fs.WriteError>{{return fs.write_text_new(root,\"outbox/report.txt\",text);}} match fs.read_root(){{result.Result::Ok{{value:reader}}=>{{match fs.create_root(){{result.Result::Ok{{value:writer}}=>{{match read(reader){{result.Result::Ok{{value:text}}=>{{print(write(writer,text));}} result.Result::Err{{error:e}}=>{{print(e);}}}}}} result.Result::Err{{error:e}}=>{{print(e);}}}}}} result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let p = checked(&source);
    let mut host = w.host();
    assert_eq!(p.run_with_io(&mut host).unwrap(), ["Ok{value: 5}"]);
    assert_eq!(
        fs::read_to_string(w.root.join("outbox/report.txt")).unwrap(),
        "hello"
    );
    assert_eq!(host.report().authority.events.len(), 3);
    assert_eq!(host.report().attempted_operations, 2);
    assert!(
        p.modules()[stdlib::FS_KEY]
            .semantic()
            .symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Opaque)
    );
}
#[test]
fn root_denial_and_generic_forwarding_never_reveal_or_forge_native_values() {
    let source = format!(
        "{IMPORT} fn identity<T>(x:T)->T{{return x;}} match fs.read_root(){{result.Result::Ok{{value:root}}=>{{result.discard(fs.read_text(identity(root),\"input.txt\"));}} result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let p = checked(&source);
    let mut host = IoHost::new_explicit(None, None).unwrap();
    assert_eq!(p.run_with_io(&mut host).unwrap(), ["AuthorityDenied{}"]);
    assert_eq!(host.report().attempted_operations, 0);
    assert_eq!(host.report().authority.events.len(), 1);
    assert!(matches!(
        host.report().authority.events[0].outcome,
        IoOutcome::Error {
            error: IoError::AuthorityDenied
        }
    ));
}

#[test]
fn opaque_source_recovery_and_checked_rename_preserve_nominal_generic_types() {
    let source = "opaque Token;opaque Other;record Box<T>{value:T} fn identity<T>(x:T)->T{return x;} fn echo(x:Box<Token>)->Box<Token>{return identity(x);}";
    let c = compile(source).unwrap();
    let target = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "Token")
        .unwrap();
    let renamed = origin_lang::edit::rename(
        &c,
        &origin_lang::edit::RenameRequest {
            schema_version: protocol::RENAME_SCHEMA.into(),
            expected_source: source.into(),
            symbol_id: target.id.clone(),
            new_name: "Seal".into(),
        },
    )
    .unwrap();
    assert!(renamed.new_source.contains("Box<Seal>"));
    assert!(!renamed.new_source.contains("Box<Token>"));
    assert!(
        compile(&renamed.new_source)
            .unwrap()
            .run()
            .unwrap()
            .is_empty()
    );
    let formatted = format(source).unwrap().formatted_source;
    assert!(!format(&formatted).unwrap().changed);
    let recovery = origin_lang::parse_recovering("let x=1 opaque Token; opaque Later;").unwrap();
    assert!(!recovery.syntax_valid());
    assert!(
        recovery
            .program
            .opaques
            .iter()
            .any(|o| o.name.text == "Later")
    );
}
#[test]
fn opaque_values_in_lists_records_and_generic_forwarders_remain_non_printable() {
    for source in [
        "opaque Token;fn bad(x:List<Token>){print(x);}",
        "opaque Token;record Box<T>{value:T} fn bad(x:Box<Token>){print(x);}",
        "opaque Token;fn bad(x:Token){print(x==x);}",
    ] {
        assert!(compile(source).is_err());
    }
    assert_eq!(
        compile("opaque Token;fn bad(x:Token)->Int{return x;}")
            .unwrap_err()
            .code,
        "E0203"
    );
}
#[test]
fn explicit_mode_stops_a_helper_from_bypassing_its_read_parameter_via_legacy_io() {
    let w = Workspace::new();
    let source = format!(
        "{IMPORT} fn helper(reader:fs.ReadDir){{match io.write_text_new(\"bypass.txt\",\"x\"){{io.WriteResult::Ok{{bytes:_}}=>{{assert(false);}}io.WriteResult::Err{{error:e,created:_,bytes:_}}=>{{print(e);}}}}result.discard(fs.read_text(reader,\"inbox/input.txt\"));}} match fs.read_root(){{result.Result::Ok{{value:reader}}=>{{helper(reader);}}result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let mut host = w.host();
    assert_eq!(
        checked(&source).run_with_io(&mut host).unwrap(),
        ["AuthorityDenied{}"]
    );
    assert!(!w.root.join("bypass.txt").exists());
    assert_eq!(host.report().events.len(), 2);
}
#[test]
fn effect_sites_distinguish_entry_argument_and_ambient_authority() {
    use origin_lang::effects::{AuthoritySource, Effect};
    let source = format!(
        "{IMPORT} fn helper(root:fs.ReadDir){{result.discard(fs.read_text(root,\"input\"));}} match fs.read_root(){{result.Result::Ok{{value:r}}=>{{helper(r);}}result.Result::Err{{error:e}}=>{{print(e);}}}} if false{{let old=io.read_text(\"legacy\");}}"
    );
    let p = checked(&source);
    let report = p.effects();
    assert!(report.effect_universe.contains(&Effect::AuthorityRead));
    assert_eq!(report.potential_grants.len(), 1);
    let sites: Vec<_> = report.nodes.iter().flat_map(|n| &n.sites).collect();
    assert!(
        sites
            .iter()
            .any(|s| s.authority == AuthoritySource::Entry && s.authority_argument.is_none())
    );
    assert!(
        sites
            .iter()
            .any(|s| s.authority == AuthoritySource::Argument && s.authority_argument == Some(0))
    );
    assert!(
        sites
            .iter()
            .any(|s| s.authority == AuthoritySource::Ambient)
    );
}

#[test]
fn copied_and_narrowed_authorities_share_byte_limits_and_never_create_on_budget_failure() {
    let w = Workspace::new();
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        Some(&w.root),
        IoLimits {
            read_bytes: 5,
            write_bytes: 2,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let child = host.narrow_read(&root, "inbox").unwrap();
    assert_eq!(host.read_text_at(&child, "input.txt").unwrap(), "hello");
    assert_eq!(
        host.read_text_at(&root.clone(), "inbox/input.txt"),
        Err(IoError::LimitReached)
    );
    assert_eq!(host.report().bytes_read, 5);
    let root = host.create_authority().unwrap();
    let child = host.narrow_create(&root, "outbox").unwrap();
    host.write_text_new_at(&child, "first.txt", "ok").unwrap();
    let error = host
        .write_text_new_at(&root.clone(), "outbox/second.txt", "x")
        .unwrap_err();
    assert_eq!(error.error, IoError::LimitReached);
    assert!(!error.created);
    assert_eq!(error.bytes, 0);
    assert!(!w.root.join("outbox/second.txt").exists());
}
#[test]
fn authority_module_and_opaque_types_are_readonly_and_cannot_be_overridden() {
    let source = format!("{IMPORT} let r=fs.read_root();result.discard(r);");
    let p = checked(&source);
    let mut sources = p.sources();
    sources.insert(stdlib::FS_KEY.into(), "opaque ReadDir;".into());
    assert_eq!(
        project::compile_project("main.origin", &sources)
            .unwrap_err()
            .diagnostic
            .code,
        "E0508"
    );
    let target = p.modules()[stdlib::FS_KEY]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::Opaque)
        .unwrap();
    assert!(
        project::rename(
            &p,
            &project::ProjectRenameRequest {
                schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                expected_sources: p.sources(),
                symbol_id: target.id.clone(),
                new_name: "Replacement".into()
            }
        )
        .is_err()
    );
    assert!(project::compile_project(stdlib::FS_KEY, &BTreeMap::new()).is_err());
}
#[test]
fn bootstrap_depth_is_restored_across_repeated_errors_and_authority_logs_are_bounded() {
    let source = format!(
        "{IMPORT} var i=0;while i<100{{match fs.read_root(){{result.Result::Ok{{value:_}}=>{{assert(false);}}result.Result::Err{{error:_}}=>{{i=i+1;}}}}}} print(i);"
    );
    let mut host = IoHost::with_explicit_limits(
        None,
        None,
        IoLimits {
            authority_operations: 3,
            ..IoLimits::default()
        },
    )
    .unwrap();
    assert_eq!(checked(&source).run_with_io(&mut host).unwrap(), ["100"]);
    assert_eq!(host.report().authority.events.len(), 3);
    assert_eq!(host.report().authority.attempted_operations, 100);
    assert_eq!(host.report().authority.unrecorded_limit_rejections, 97);
    assert_eq!(host.report().attempted_operations, 0);
}
