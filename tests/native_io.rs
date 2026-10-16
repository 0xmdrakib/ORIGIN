use origin_lang::{
    host_io::{IoError, IoHost, ScopedIoBoundary},
    project,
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
        let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/native-io-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("inbox")).unwrap();
        fs::create_dir(root.join("outbox")).unwrap();
        fs::write(root.join("inbox/input.txt"), "original").unwrap();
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
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/native-io-tests"),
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

#[test]
fn scoped_handle_boundary_is_reported_without_serializing_host_roots_or_handles() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let child = host.narrow_read(&root, "inbox").unwrap();
    assert_eq!(host.read_text_at(&child, "input.txt").unwrap(), "original");
    assert_eq!(
        host.report().scoped_boundary,
        ScopedIoBoundary::DirectoryHandles
    );
    let text = serde_json::to_string(host.report()).unwrap();
    assert!(text.contains("\"scoped_boundary\":\"directory_handles\""));
    let encoded_root = serde_json::to_string(w.root.to_string_lossy().as_ref()).unwrap();
    assert!(!text.contains(encoded_root.trim_matches('"')));
    let debug = format!("{child:?}");
    assert!(!debug.contains("handle") && !debug.contains("root") && !debug.contains("inbox"));
}

#[test]
fn source_trap_keeps_native_write_evidence_and_releases_temporary_interpreter_tokens() {
    let w = Workspace::new();
    let source = r#"import "std:fs" as fs;import "std:result" as result;
match fs.create_root(){result.Result::Ok{value:root}=>{
match fs.create_scope(root,"outbox"){result.Result::Ok{value:child}=>{
match fs.write_text_new(child,"report.txt","committed"){result.Result::Ok{value:n}=>{assert(n==9);}result.Result::Err{error:_}=>{assert(false);}}
assert(false);
} result.Result::Err{error:_}=>{assert(false);}}
}result.Result::Err{error:_}=>{assert(false);}}"#;
    let mut host = w.host();
    assert!(checked(source).run_with_io(&mut host).is_err());
    assert_eq!(
        fs::read(w.root.join("outbox/report.txt")).unwrap(),
        b"committed"
    );
    assert_eq!(host.report().bytes_written, 9);
    assert!(host.report().events[0].created);
    drop(host);
    // Once the interpreter and host are gone, its child handles cannot remain
    // leaked in a process-global table. Both directories can be renamed.
    let moved = w.root.join("moved");
    fs::rename(w.root.join("outbox"), &moved).unwrap();
    fs::rename(&moved, w.root.join("outbox")).unwrap();
}

#[test]
fn normal_and_propagated_returns_release_native_child_handles_after_execution() {
    let w = Workspace::new();
    for fail in [false, true] {
        let source = format!(
            r#"import "std:fs" as fs;import "std:result" as result;import "std:io" as io;
fn task(root:fs.ReadDir)->result.Result<Text,io.Error>{{
let child=fs.read_scope(root,"inbox")?;
if {fail} {{ let missing = fs.read_text(child,"missing.txt")?; return result.ok(missing); }}
return fs.read_text(child,"input.txt");
}}
match fs.read_root(){{result.Result::Ok{{value:root}}=>{{match task(root){{result.Result::Ok{{value:text}}=>{{assert(!{fail});assert(text=="original");}}result.Result::Err{{error:e}}=>{{assert({fail});assert(e==io.Error::NotFound());}}}}}}result.Result::Err{{error:_}}=>{{assert(false);}}}}"#
        );
        let mut host = w.host();
        checked(&source).run_with_io(&mut host).unwrap();
        drop(host);
        let moved = w.root.join("moved");
        fs::rename(w.root.join("inbox"), &moved).unwrap();
        fs::rename(&moved, w.root.join("inbox")).unwrap();
    }
}

#[cfg(windows)]
fn exclusive_file(path: &std::path::Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(path)
        .unwrap()
}
#[cfg(windows)]
#[test]
fn configured_directory_remains_pinned_until_host_and_all_root_copies_are_dropped() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let copy = root.clone();
    let moved = w.root.with_extension("moved");
    assert!(fs::rename(&w.root, &moved).is_err());
    drop(host);
    assert!(fs::rename(&w.root, &moved).is_err());
    drop(root);
    assert!(fs::rename(&w.root, &moved).is_err());
    drop(copy);
    fs::rename(&w.root, &moved).unwrap();
    fs::rename(&moved, &w.root).unwrap();
}
#[cfg(windows)]
#[test]
fn narrowed_directory_is_pinned_until_every_delegated_copy_is_released() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let child = host.narrow_read(&root, "inbox").unwrap();
    let copy = child.clone();
    drop(host);
    drop(root);
    let original = w.root.join("inbox");
    let moved = w.root.join("moved");
    assert!(fs::rename(&original, &moved).is_err());
    drop(child);
    assert!(fs::rename(&original, &moved).is_err());
    drop(copy);
    fs::rename(&original, &moved).unwrap();
    fs::rename(&moved, &original).unwrap();
}
#[cfg(windows)]
#[test]
fn revoked_token_is_unusable_but_retains_its_handle_until_its_last_copy_is_dropped() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let child = host.narrow_read(&root, "inbox").unwrap();
    host.revoke_authorities();
    assert_eq!(
        host.read_text_at(&child, "input.txt"),
        Err(IoError::AuthorityDenied)
    );
    drop(root);
    drop(host);
    let original = w.root.join("inbox");
    let moved = w.root.join("moved");
    assert!(fs::rename(&original, &moved).is_err());
    drop(child);
    fs::rename(&original, &moved).unwrap();
    fs::rename(&moved, &original).unwrap();
}
#[cfg(windows)]
#[test]
fn successful_and_failed_native_reads_close_file_handles_while_authority_remains_live() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let path = w.root.join("inbox/input.txt");
    assert_eq!(
        host.read_text_at(&root, "inbox/input.txt").unwrap(),
        "original"
    );
    drop(exclusive_file(&path));
    fs::write(&path, [0xff]).unwrap();
    assert_eq!(
        host.read_text_at(&root, "inbox/input.txt"),
        Err(IoError::InvalidUtf8)
    );
    drop(exclusive_file(&path));
    assert_eq!(host.report().bytes_read, 9);
}
#[cfg(windows)]
#[test]
fn native_create_sync_and_existing_file_failure_leave_no_open_file_handle() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.create_authority().unwrap();
    host.write_text_new_at(&root, "outbox/report.txt", "ready")
        .unwrap();
    let path = w.root.join("outbox/report.txt");
    drop(exclusive_file(&path));
    assert_eq!(
        host.write_text_new_at(&root, "outbox/report.txt", "replace")
            .unwrap_err()
            .error,
        IoError::AlreadyExists
    );
    drop(exclusive_file(&path));
    assert_eq!(fs::read(&path).unwrap(), b"ready");
}

#[cfg(unix)]
#[test]
fn narrowed_directory_retains_object_identity_after_namespace_replacement() {
    let w = Workspace::new();
    let mut host = w.host();
    let root = host.read_authority().unwrap();
    let child = host.narrow_read(&root, "inbox").unwrap();
    fs::rename(w.root.join("inbox"), w.root.join("moved")).unwrap();
    fs::create_dir(w.root.join("inbox")).unwrap();
    fs::write(w.root.join("inbox/input.txt"), "replacement").unwrap();
    assert_eq!(host.read_text_at(&child, "input.txt").unwrap(), "original");
    assert_eq!(
        host.read_text_at(&root, "inbox/input.txt").unwrap(),
        "replacement"
    );
}
#[cfg(unix)]
#[test]
fn scoped_symlinks_cannot_read_narrow_or_create_outside_the_granted_directory() {
    use std::os::unix::fs::symlink;
    let w = Workspace::new();
    let outside = Workspace::new();
    let mut host = w.host();
    symlink(&outside.root, w.root.join("escape")).unwrap();
    symlink("inbox", w.root.join("alias")).unwrap();
    let read = host.read_authority().unwrap();
    let create = host.create_authority().unwrap();
    assert_eq!(
        host.read_text_at(&read, "escape/inbox/input.txt"),
        Err(IoError::PermissionDenied)
    );
    assert_eq!(
        host.narrow_read(&read, "escape").unwrap_err(),
        IoError::PermissionDenied
    );
    assert_eq!(
        host.write_text_new_at(&create, "escape/outbox/leak.txt", "leak")
            .unwrap_err()
            .error,
        IoError::PermissionDenied
    );
    assert!(!outside.root.join("outbox/leak.txt").exists());
    let alias = host.narrow_read(&read, "alias").unwrap();
    assert_eq!(host.read_text_at(&alias, "input.txt").unwrap(), "original");
}
