use origin_lang::{
    effects::Effect,
    host_io::{CloseReason, IoError, IoHost, IoLimits, ResourceOperation},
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
    fn new(bytes: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/resource-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("input.txt"), bytes).unwrap();
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }
    fn host(&self) -> IoHost {
        IoHost::new_explicit(Some(&self.root), None).unwrap()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/resource-tests"),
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
fn task(body: &str) -> String {
    format!(
        r#"{IMPORT} fn task(root:fs.ReadDir)->result.Result<Int,io.Error>{{{body}}}
match fs.read_root(){{result.Result::Ok{{value:root}}=>{{match task(root){{result.Result::Ok{{value:n}}=>{{print(n);}}result.Result::Err{{error:e}}=>{{print(e);}}}}}}result.Result::Err{{error:e}}=>{{print(e);}}}}"#
    )
}
fn reasons(host: &IoHost) -> Vec<CloseReason> {
    host.report()
        .resources
        .events
        .iter()
        .filter_map(|e| e.reason)
        .collect()
}
fn assert_closed(host: &IoHost, count: u32) {
    assert_eq!(host.report().resources.live_handles, 0);
    assert_eq!(host.report().resources.opened_handles, count);
    assert_eq!(host.report().resources.closed_handles, count);
}

#[test]
fn a_callback_trap_closes_its_callers_owned_reader() {
    let workspace = Workspace::new(b"row\n");
    let mut host = workspace.host();
    let source = task(
        "using file=fs.open_read(root,\"input.txt\"){let callback=fn fail;callback(1);return result.Result::Ok(value:0);}else error{return result.Result::Err(error:error);}",
    );
    let source = format!("{source} fn fail(value:Int)->Int{{return value/0;}}");
    let checked = checked(&source);
    assert_eq!(
        checked.run_with_io(&mut host).unwrap_err().diagnostic.code,
        "E0304"
    );
    assert_closed(&host, 1);
    assert_eq!(reasons(&host), [CloseReason::Trap]);
}

#[test]
fn a_function_value_receives_explicit_authority_and_keeps_shared_io_limits() {
    let workspace = Workspace::new(b"row\n");
    let source = format!(
        "{IMPORT}match fs.read_root(){{result.Result::Ok{{value:root}}=>{{let load=fn fs.read_text;print(load(root,\"input.txt\"));}}result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let checked = checked(&source);
    let mut host = workspace.host();
    assert_eq!(
        checked.run_with_io(&mut host).unwrap(),
        ["Ok{value: \"row\\n\"}"]
    );
    assert_eq!(host.report().bytes_read, 4);
    let mut host = IoHost::with_explicit_limits(
        Some(&workspace.root),
        None,
        IoLimits {
            operations: 0,
            ..IoLimits::default()
        },
    )
    .unwrap();
    assert_eq!(
        checked.run_with_io(&mut host).unwrap(),
        ["Err{error: LimitReached{}}"]
    );
    assert_eq!(host.report().bytes_read, 0);
    let report = checked.effects();
    assert_eq!(
        report.potential_grants,
        [origin_lang::effects::GrantKind::Read]
    );
    assert_eq!(report.function_value_targets.len(), 1);
    assert!(
        report
            .nodes
            .iter()
            .find(|n| n.kind == origin_lang::effects::NodeKind::Script)
            .unwrap()
            .transitive
            .contains(&Effect::FileRead)
    );
}

#[test]
fn closures_capture_explicit_authority_and_own_readers_per_invocation() {
    let workspace = Workspace::new(b"row\n");
    let source = format!(
        "{IMPORT}match fs.read_root(){{result.Result::Ok{{value:root}}=>{{let load=fn [root]()->result.Result<Text,io.Error>{{using file=fs.open_read(root,\"input.txt\"){{let line=fs.read_line(file)?;return result.Result::Ok(value:line.text);}}else error{{return result.Result::Err(error:error);}}}};print(load());print(load());}}result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let checked = checked(&source);
    let mut host = workspace.host();
    assert_eq!(
        checked.run_with_io(&mut host).unwrap(),
        ["Ok{value: \"row\\n\"}", "Ok{value: \"row\\n\"}"]
    );
    assert_closed(&host, 2);
    assert_eq!(reasons(&host), [CloseReason::Return, CloseReason::Return]);
    let module = checked.modules()["main.origin"].semantic();
    assert_eq!(
        module.resource_scopes[0].owner,
        module.closures[0].symbol_id
    );
    let report = checked.effects();
    let closure = report
        .nodes
        .iter()
        .find(|n| n.kind == origin_lang::effects::NodeKind::Closure)
        .unwrap();
    assert!(
        closure.transitive.contains(&Effect::FileRead)
            && closure.transitive.contains(&Effect::ResourceClose)
    );
}

#[test]
fn captured_closure_traps_keep_the_callers_resource_cleanup() {
    let workspace = Workspace::new(b"row\n");
    let mut host = workspace.host();
    let source = task(
        "using file=fs.open_read(root,\"input.txt\"){let zero=0;let op=fn [zero](value:Int)->Int{return value/zero;};op(1);return result.Result::Ok(value:0);}else error{return result.Result::Err(error:error);}",
    );
    assert_eq!(
        checked(&source)
            .run_with_io(&mut host)
            .unwrap_err()
            .diagnostic
            .code,
        "E0304"
    );
    assert_closed(&host, 1);
    assert_eq!(reasons(&host), [CloseReason::Trap]);
}

#[test]
fn native_map_callbacks_keep_per_invocation_reader_ownership() {
    let workspace = Workspace::new(b"row\n");
    let source = format!(
        "{IMPORT}import \"std:list\" as list;match fs.read_root(){{result.Result::Ok{{value:root}}=>{{let load=fn [root](path:Text)->result.Result<Text,io.Error>{{using file=fs.open_read(root,path){{let line=fs.read_line(file)?;return result.Result::Ok(value:line.text);}}else error{{return result.Result::Err(error:error);}}}};print(list.map([\"input.txt\",\"input.txt\"],load));}}result.Result::Err{{error:e}}=>{{print(e);}}}}"
    );
    let unit = checked(&source);
    let mut host = workspace.host();
    let measured = unit.run_measured_with_io(&mut host);
    assert_eq!(
        measured.result.unwrap(),
        ["[Ok{value: \"row\\n\"}, Ok{value: \"row\\n\"}]"]
    );
    assert_eq!(measured.metrics.native_callbacks, 2);
    assert_closed(&host, 2);
    assert_eq!(reasons(&host), [CloseReason::Return, CloseReason::Return]);
}

#[test]
fn a_native_callback_trap_releases_its_callers_reader_and_keeps_metrics() {
    let workspace = Workspace::new(b"row\n");
    let mut host = workspace.host();
    let source = task(
        "using file=fs.open_read(root,\"input.txt\"){let zero=0;list.map([1,2],fn [zero](n:Int)->Int{return n/zero;});return result.Result::Ok(value:0);}else error{return result.Result::Err(error:error);}",
    );
    let source = format!("import \"std:list\" as list;{source}");
    let measured = checked(&source).run_measured_with_io(&mut host);
    assert_eq!(measured.result.unwrap_err().diagnostic.code, "E0304");
    assert_eq!(measured.metrics.native_callbacks, 1);
    assert_closed(&host, 1);
    assert_eq!(reasons(&host), [CloseReason::Trap]);
}
#[test]
fn native_lines_preserve_utf8_across_buffers_crlf_final_lines_and_stable_eof() {
    let data = format!("{}😀\r\nবাংলা\nlast", "a".repeat(8191));
    let w = Workspace::new(data.as_bytes());
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let reader = host.open_read(&root, "input.txt").unwrap();
    for expected in [
        format!("{}😀\r\n", "a".repeat(8191)),
        "বাংলা\n".into(),
        "last".into(),
    ] {
        let line = host.read_line(&reader).unwrap();
        assert!(!line.end);
        assert_eq!(line.text, expected);
    }
    for _ in 0..2 {
        let end = host.read_line(&reader).unwrap();
        assert!(end.end && end.text.is_empty());
    }
    assert_eq!(host.report().bytes_read, data.len() as u64);
    assert!(host.close_read(&reader, CloseReason::Explicit));
    assert!(!host.close_read(&reader, CloseReason::Explicit));
    assert_closed(&host, 1);
    assert_eq!(host.read_line(&reader), Err(IoError::AuthorityDenied));
    let mut sequences: Vec<_> = host
        .report()
        .events
        .iter()
        .map(|e| e.sequence)
        .chain(host.report().authority.events.iter().map(|e| e.sequence))
        .chain(host.report().resources.events.iter().map(|e| e.sequence))
        .collect();
    let before = sequences.len();
    sequences.sort_unstable();
    sequences.dedup();
    assert_eq!(sequences.len(), before);
}
#[test]
fn native_prefetch_counts_physical_bytes_and_exact_budget_uses_only_one_probe() {
    let w = Workspace::new(b"one\ntwo\n");
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        None,
        IoLimits {
            read_bytes: 4,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let reader = host.open_read(&root, "input.txt").unwrap();
    assert_eq!(host.read_line(&reader).unwrap().text, "one\n");
    assert_eq!(host.report().bytes_read, 4);
    assert_eq!(host.read_line(&reader), Err(IoError::LimitReached));
    assert_eq!(host.report().bytes_read, 5);
    assert_eq!(host.read_line(&reader), Err(IoError::LimitReached));
    assert_eq!(host.report().bytes_read, 5);
    assert!(host.close_read(&reader, CloseReason::Explicit));
    assert_closed(&host, 1);
}
#[test]
fn live_reader_limit_recovers_capacity_without_reusing_closed_identities() {
    let w = Workspace::new(b"ok");
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        None,
        IoLimits {
            resources: 1,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let first = host.open_read(&root, "input.txt").unwrap();
    assert_eq!(
        host.open_read(&root, "input.txt"),
        Err(IoError::LimitReached)
    );
    host.close_read(&first, CloseReason::Explicit);
    let second = host.open_read(&root, "input.txt").unwrap();
    assert_ne!(first, second);
    assert_eq!(host.read_line(&first), Err(IoError::AuthorityDenied));
    assert_eq!(host.read_line(&second).unwrap().text, "ok");
    host.close_read(&second, CloseReason::Explicit);
    assert_closed(&host, 2);
    assert_eq!(host.report().resources.peak_handles, 1);
}
#[test]
fn foreign_and_revoked_readers_cannot_be_used_but_revoked_owners_can_always_close() {
    let w = Workspace::new(b"secret");
    let mut host = w.host();
    let mut other = w.host();
    let root = host.read_authority().unwrap();
    let reader = host.open_read(&root, "input.txt").unwrap();
    assert_eq!(other.read_line(&reader), Err(IoError::AuthorityDenied));
    assert!(!other.close_read(&reader, CloseReason::Explicit));
    assert_eq!(host.report().resources.live_handles, 1);
    host.revoke_authorities();
    assert_eq!(host.read_line(&reader), Err(IoError::AuthorityDenied));
    assert!(host.close_read(&reader, CloseReason::Explicit));
    assert_closed(&host, 1);
}
#[test]
fn close_is_not_vetoed_by_exhausted_file_attempts_or_authority_logs() {
    let w = Workspace::new(b"line");
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        None,
        IoLimits {
            operations: 1,
            authority_operations: 1,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let reader = host.open_read(&root, "input.txt").unwrap();
    host.revoke_authorities();
    assert_eq!(host.read_line(&reader), Err(IoError::LimitReached));
    assert!(host.close_read(&reader, CloseReason::Explicit));
    assert_closed(&host, 1);
    assert_eq!(host.report().events.len(), 1);
    assert_eq!(host.report().resources.events.len(), 2);
    assert_eq!(host.report().authority.unrecorded_limit_rejections, 1);
}
#[test]
fn resource_audit_stays_bounded_after_every_possible_open_and_close() {
    let w = Workspace::new(b"");
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    for _ in 0..256 {
        let reader = host.open_read(&root, "input.txt").unwrap();
        assert!(host.close_read(&reader, CloseReason::Explicit));
    }
    assert_eq!(
        host.open_read(&root, "input.txt"),
        Err(IoError::LimitReached)
    );
    assert_closed(&host, 256);
    assert_eq!(host.report().resources.events.len(), 512);
    assert_eq!(host.report().resources.peak_handles, 1);
}
#[test]
fn source_return_owns_reader_and_non_generic_helpers_only_borrow_it() {
    let w = Workspace::new("বাংলা😀\n".as_bytes());
    let source = task(
        r#"using file=fs.open_read(root,"input.txt"){let line=next(file)?;return result.ok(len(line.text));}else error{return result.err(error);}"#,
    ) + r#" fn next(file:fs.ReadFile)->result.Result<fs.TextLine,io.Error>{return fs.read_line(file);}"#;
    let mut host = w.host();
    assert_eq!(checked(&source).run_with_io(&mut host).unwrap(), ["7"]);
    assert_closed(&host, 1);
    assert_eq!(reasons(&host), [CloseReason::Return]);
}
#[test]
fn source_lexical_exit_and_nested_return_close_in_lifo_order() {
    let w = Workspace::new(b"ok");
    let source = task(
        r#"using first=fs.open_read(root,"input.txt"){using second=fs.open_read(root,"input.txt"){return result.ok(9);}else e{return result.err(e);}}else e{return result.err(e);}"#,
    );
    let mut host = w.host();
    assert_eq!(checked(&source).run_with_io(&mut host).unwrap(), ["9"]);
    assert_closed(&host, 2);
    assert_eq!(host.report().resources.peak_handles, 2);
    let closed: Vec<_> = host
        .report()
        .resources
        .events
        .iter()
        .filter(|e| e.operation == ResourceOperation::CloseRead)
        .map(|e| e.resource)
        .collect();
    assert_eq!(closed, [2, 1]);
    assert_eq!(reasons(&host), [CloseReason::Return, CloseReason::Return]);
    let source = task(
        r#"using file=fs.open_read(root,"input.txt"){let line=fs.read_line(file)?;assert(line.text=="ok");}else e{return result.err(e);}return result.ok(1);"#,
    );
    let mut host = w.host();
    checked(&source).run_with_io(&mut host).unwrap();
    assert_eq!(reasons(&host), [CloseReason::ScopeExit]);
}
#[test]
fn source_propagation_and_invalid_utf8_preserve_error_and_close_before_return() {
    let w = Workspace::new(&[0xff]);
    let source = task(
        r#"using file=fs.open_read(root,"input.txt"){let line=fs.read_line(file)?;return result.ok(len(line.text));}else e{return result.err(e);}"#,
    );
    let mut host = w.host();
    assert_eq!(
        checked(&source).run_with_io(&mut host).unwrap(),
        ["InvalidUtf8{}"]
    );
    assert_closed(&host, 1);
    assert_eq!(reasons(&host), [CloseReason::Propagate]);
    assert_eq!(host.report().bytes_read, 1);
}
#[test]
fn source_trap_fuel_and_depth_failure_still_close_without_running_cleanup_code() {
    let w = Workspace::new(b"ok");
    for body in ["assert(false);", "while true{}", "spin(file);"] {
        let source = task(&format!(
            r#"using file=fs.open_read(root,"input.txt"){{{body}}}else e{{return result.err(e);}}return result.ok(1);"#
        )) + "fn spin(file:fs.ReadFile){spin(file);}";
        let mut host = w.host();
        assert!(checked(&source).run_with_io(&mut host).is_err());
        assert_closed(&host, 1);
        assert_eq!(reasons(&host), [CloseReason::Trap]);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            drop(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(w.root.join("input.txt"))
                    .unwrap(),
            );
        }
    }
}
#[test]
fn loop_continue_and_break_release_each_iteration_before_next_open() {
    let w = Workspace::new(b"ok");
    let source = format!(
        r#"{IMPORT} match fs.read_root(){{result.Result::Ok{{value:root}}=>{{var n=0;while n<3{{using file=fs.open_read(root,"input.txt"){{n=n+1;if n<3{{continue;}}break;}}else e{{assert(false);}}}}print(n);}}result.Result::Err{{error:_}}=>{{assert(false);}}}}"#
    );
    let mut host = w.host();
    assert_eq!(checked(&source).run_with_io(&mut host).unwrap(), ["3"]);
    assert_closed(&host, 3);
    assert_eq!(
        reasons(&host),
        [
            CloseReason::Continue,
            CloseReason::Continue,
            CloseReason::Break
        ]
    );
    assert_eq!(host.report().resources.peak_handles, 1);
}
#[test]
fn open_failure_takes_error_branch_without_acquiring_a_resource() {
    let w = Workspace::new(b"ok");
    let source = task(
        r#"using file=fs.open_read(root,"missing"){return result.ok(1);}else error{return result.err(error);}"#,
    );
    let mut host = w.host();
    assert_eq!(
        checked(&source).run_with_io(&mut host).unwrap(),
        ["NotFound{}"]
    );
    assert_closed(&host, 0);
    assert_eq!(host.report().attempted_operations, 1);
}
#[test]
fn run_cleanup_preserves_readers_owned_by_the_embedding_host() {
    let w = Workspace::new(b"host");
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let existing = host.open_read(&root, "input.txt").unwrap();
    let source = task(
        r#"using file=fs.open_read(root,"input.txt"){assert(false);}else e{return result.err(e);}return result.ok(1);"#,
    );
    assert!(checked(&source).run_with_io(&mut host).is_err());
    assert_eq!(host.report().resources.live_handles, 1);
    assert_eq!(host.read_line(&existing).unwrap().text, "host");
    host.close_read(&existing, CloseReason::Explicit);
    assert_closed(&host, 2);
}
#[test]
fn unrestricted_generic_alias_container_and_return_escapes_are_rejected() {
    let cases = [
        (
            r#"fn leak(envelope:fs.ReadOpenResult)->Int{return 1;}"#,
            "E0271",
        ),
        (
            r#"fn leak(file:fs.ReadFile)->fs.ReadFile{return file;}"#,
            "E0271",
        ),
        (r#"record Bad{file:fs.ReadFile}"#, "E0271"),
        (r#"enum Bad{Stored{file:fs.ReadFile}}"#, "E0271"),
        (r#"record A{b:B}record B{file:fs.ReadFile}"#, "E0271"),
        (
            r#"fn leak(root:fs.ReadDir)->fs.ReadOpenResult{return fs.open_read(root,"x");}"#,
            "E0271",
        ),
        (r#"fn leak(file:fs.ReadFile){let copy=file;}"#, "E0271"),
        (r#"fn leak(file:fs.ReadFile){let copies=[file];}"#, "E0271"),
        (
            r#"fn identity<T>(x:T)->T{return x;}fn leak(file:fs.ReadFile){identity(file);}"#,
            "E0273",
        ),
        (
            r#"record Box<T>{value:T}fn leak(file:fs.ReadFile){let boxed=Box(value:file);}"#,
            "E0273",
        ),
        (
            r#"fn leak(file:fs.ReadFile){let boxed=result.ok::<fs.ReadFile,io.Error>(file);}"#,
            "E0273",
        ),
        (r#"fn leak<T>(file:fs.ReadFile)->Int{return 1;}"#, "E0273"),
        (
            r#"fn leak(root:fs.ReadDir){let file=fs.open_read(root,"x");}"#,
            "E0270",
        ),
        (r#"let forged=fs.ReadFile();"#, "E0260"),
        (r#"using file=io.read_text("x"){}else error{}"#, "E0272"),
    ];
    for (source, expected) in cases {
        let error = project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), format!("{IMPORT}{source}"))]),
        )
        .unwrap_err();
        assert_eq!(
            error.diagnostic.code, expected,
            "{source}: {}",
            error.diagnostic.message
        );
    }
}
#[test]
fn reader_and_error_bindings_have_separate_scopes_and_all_path_return_rules() {
    for body in [
        r#"using file=fs.open_read(root,"input.txt"){}else error{print(file);}return result.ok(1);"#,
        r#"using file=fs.open_read(root,"input.txt"){print(error);}else error{}return result.ok(1);"#,
        r#"using file=fs.open_read(root,"input.txt"){return result.ok(1);}else error{}"#,
    ] {
        assert!(
            project::compile_project(
                "main.origin",
                &BTreeMap::from([("main.origin".into(), task(body))])
            )
            .is_err()
        );
    }
}
#[test]
fn source_metadata_effects_and_checked_rename_preserve_the_lifetime_contract() {
    let w = Workspace::new(b"ok\n");
    let source = task(
        r#"using file=fs.open_read(root,"input.txt"){let line=fs.read_line(file)?;return result.ok(len(line.text));}else failure{return result.err(failure);}"#,
    );
    let p = checked(&source);
    let model = &p.modules()["main.origin"].semantic();
    let binding = model
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::ResourceBinding)
        .unwrap();
    assert!(!binding.mutable);
    let contract = &model.resource_scopes[0];
    assert_eq!(contract.binding, binding.id);
    assert_eq!(
        &source[contract.keyword.start..contract.keyword.end],
        "using"
    );
    assert!(
        model
            .references
            .iter()
            .any(|r| r.symbol_id == binding.id && r.role == "borrow")
    );
    let effects = p.effects();
    assert!(effects.nodes.iter().any(|n| {
        n.direct.contains(&Effect::ResourceClose)
            && n.sites
                .iter()
                .any(|s| s.target == "implicit:close_read" && s.span == contract.keyword)
    }));
    let preview = project::rename(
        &p,
        &project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: binding.id.clone(),
            new_name: "reader_handle".into(),
        },
    )
    .unwrap();
    let renamed = project::compile_project("main.origin", &preview.new_sources).unwrap();
    let mut host = w.host();
    let original = p.run_with_io(&mut host).unwrap();
    let mut host = w.host();
    assert_eq!(renamed.run_with_io(&mut host).unwrap(), original);
    assert_eq!(p.sources()["main.origin"], source);
    assert_eq!(
        renamed.modules()["main.origin"]
            .semantic()
            .resource_scopes
            .len(),
        1
    );
}

#[test]
fn exhausting_value_work_inside_owned_scopes_does_not_leak_readers() {
    let w = Workspace::new(b"small");
    let source = task(
        r#"var big="x";while len(big)<1048576{big=big+big;}
 var n=0;while n<100{using file=fs.open_read(root,"input.txt"){let copy=big;n=n+1;}else error{return result.err(error);}}return result.ok(n);"#,
    );
    let mut host = w.host();
    let error = checked(&source).run_with_io(&mut host).unwrap_err();
    assert_eq!(error.diagnostic.code, "E0313");
    assert!(host.report().resources.opened_handles > 20);
    assert_closed(&host, host.report().resources.opened_handles);
    assert_eq!(reasons(&host).last(), Some(&CloseReason::Trap));
}

#[test]
fn separate_readers_share_global_byte_accounting_without_erasing_prefetched_data() {
    let w = Workspace::new(b"one\ntwo\n");
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        None,
        IoLimits {
            read_bytes: 8,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let a = host.open_read(&root, "input.txt").unwrap();
    let b = host.open_read(&root, "input.txt").unwrap();
    assert_eq!(host.read_line(&a).unwrap().text, "one\n");
    assert_eq!(host.report().bytes_read, 8);
    assert_eq!(host.read_line(&b), Err(IoError::LimitReached));
    assert_eq!(host.report().bytes_read, 9);
    assert_eq!(host.read_line(&a).unwrap().text, "two\n");
    assert_eq!(host.report().bytes_read, 9);
    host.close_read(&a, CloseReason::Explicit);
    host.close_read(&b, CloseReason::Explicit);
    assert_closed(&host, 2);
}
#[test]
fn file_growth_after_acquisition_stops_at_one_lookahead_byte_and_closes_normally() {
    let w = Workspace::new(b"a\n");
    let mut host = IoHost::with_explicit_limits(
        Some(&w.root),
        None,
        IoLimits {
            file_bytes: 4,
            ..IoLimits::default()
        },
    )
    .unwrap();
    let root = host.read_authority().unwrap();
    let file = host.open_read(&root, "input.txt").unwrap();
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(w.root.join("input.txt"))
        .unwrap()
        .write_all(b"zzzz")
        .unwrap();
    assert_eq!(host.read_line(&file).unwrap().text, "a\n");
    assert_eq!(host.read_line(&file), Err(IoError::TooLarge));
    assert_eq!(host.report().bytes_read, 5);
    assert!(host.close_read(&file, CloseReason::Explicit));
    assert_closed(&host, 1);
}

#[test]
fn deeply_nested_source_scopes_respect_live_limit_and_unwind_all_owners() {
    let w = Workspace::new(b"ok");
    let mut body = "return result.ok(1);".to_string();
    for index in 0..33 {
        body = format!(
            r#"using file{index}=fs.open_read(root,"input.txt"){{{body}}}else error{{return result.err(error);}}"#
        );
    }
    let mut host = w.host();
    assert_eq!(
        checked(&task(&body)).run_with_io(&mut host).unwrap(),
        ["LimitReached{}"]
    );
    assert_closed(&host, 32);
    assert_eq!(host.report().resources.peak_handles, 32);
    assert_eq!(reasons(&host), vec![CloseReason::Return; 32]);
}
