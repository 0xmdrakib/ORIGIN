use origin_lang::{
    project, protocol,
    transaction::{self, ApplyRequest, Event},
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
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-privacy-tests");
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
}

impl Drop for Tree {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-privacy-tests"),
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

#[cfg(windows)]
fn acl(path: &std::path::Path) -> Result<serde_json::Value, String> {
    // Paths are data in the environment, never interpolated into PowerShell.
    // Translate identities to SIDs so the checks do not depend on OS language.
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
if ([System.IO.Directory]::Exists($env:ORIGIN_JOURNAL_PATH)) {
    $taskAcl = [System.IO.Directory]::GetAccessControl($env:ORIGIN_JOURNAL_PATH)
} else {
    $taskAcl = [System.IO.File]::GetAccessControl($env:ORIGIN_JOURNAL_PATH)
}
$taskRules = @($taskAcl.Access | ForEach-Object {
    [ordered]@{
        sid = $_.IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value
        type = $_.AccessControlType.ToString()
        inherited = $_.IsInherited
        inheritance = [int]$_.InheritanceFlags
        propagation = [int]$_.PropagationFlags
        rights = [int]$_.FileSystemRights
    }
} | Sort-Object sid,type,rights,inherited,inheritance,propagation)
[ordered]@{
    owner = $taskAcl.GetOwner([System.Security.Principal.SecurityIdentifier]).Value
    protected = $taskAcl.AreAccessRulesProtected
    sddl = $taskAcl.GetSecurityDescriptorSddlForm([System.Security.AccessControl.AccessControlSections]::All)
    rules = $taskRules
} | ConvertTo-Json -Depth 6 -Compress
"#;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("ORIGIN_JOURNAL_PATH", path)
        .output()
        .map_err(|e| {
            format!(
                "cannot run PowerShell ACL inspection for {}: {e}",
                path.display()
            )
        })?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(format!(
            "PowerShell ACL inspection failed for {}: status={:?}, stdout={}, stderr={}",
            path.display(),
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| {
        format!(
            "PowerShell ACL inspection produced invalid JSON for {}: {e}; stdout={}",
            path.display(),
            String::from_utf8_lossy(&output.stdout),
        )
    })
}

#[cfg(windows)]
fn private_acl(value: &serde_json::Value, directory: bool) {
    let rules = value["rules"].as_array().expect("ACL rules array");
    assert_eq!(rules.len(), 2, "private WAL ACL: {value}");
    let identities: std::collections::BTreeSet<_> = rules
        .iter()
        .map(|rule| rule["sid"].as_str().expect("ACE SID"))
        .collect();
    assert_eq!(identities, ["S-1-3-4", "S-1-5-18"].into_iter().collect());
    for rule in rules {
        assert_eq!(rule["type"], "Allow", "WAL ACE: {rule}");
        assert_eq!(rule["inherited"], !directory, "WAL ACE: {rule}");
        // FileSystemRights.FullControl = 0x1f01ff. Checking the numeric value
        // also avoids localized permission strings from the shell adapter.
        assert_eq!(rule["rights"], 0x1f01ff, "WAL ACE: {rule}");
        if directory {
            assert_eq!(rule["inheritance"], 3, "object/container inheritance");
            assert_eq!(rule["propagation"], 0, "ordinary child propagation");
        }
    }
    assert_eq!(
        value["protected"], directory,
        "WAL DACL protection: {value}"
    );
}

#[test]
#[cfg(windows)]
fn prepared_journal_acl_is_private_and_apply_preserves_source_acls() {
    let tree = Tree::new();
    let request = tree.request();
    let before: std::collections::BTreeMap<_, _> = request
        .expected_sources
        .keys()
        .map(|path| {
            let value = acl(&tree.0.join(path)).unwrap_or_else(|e| panic!("{e}"));
            (path.clone(), value)
        })
        .collect();
    let mut prepared = false;
    let report = transaction::apply_observed(&tree.0, &request, |event| {
        if matches!(event, Event::Prepared) {
            prepared = true;
            // Source handles are deliberately locked at this point; only WAL
            // metadata is read from this independent process.
            private_acl(&acl(&tree.0.join(".origin-edit"))?, true);
            private_acl(&acl(&tree.0.join(".origin-edit/journal.json"))?, false);
        }
        Ok(())
    })
    .unwrap();
    assert!(prepared, "actual prepared journal was not observed");
    assert!(!report.pending_cleanup);
    for (path, old) in before {
        assert_eq!(
            acl(&tree.0.join(&path)).unwrap_or_else(|e| panic!("{e}")),
            old,
            "source ACL changed: {path}"
        );
    }
    assert!(!tree.0.join(".origin-edit").exists());
    assert_eq!(
        project::load(tree.0.join("main.origin"))
            .unwrap()
            .run()
            .unwrap(),
        ["42"]
    );
}

#[test]
#[cfg(unix)]
fn prepared_journal_modes_are_private_and_apply_preserves_source_permissions() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let tree = Tree::new();
    for (path, mode) in [("lib.origin", 0o640), ("main.origin", 0o604)] {
        fs::set_permissions(tree.0.join(path), fs::Permissions::from_mode(mode)).unwrap();
    }
    let request = tree.request();
    let before: std::collections::BTreeMap<_, _> = request
        .expected_sources
        .keys()
        .map(|path| {
            let metadata = fs::metadata(tree.0.join(path)).unwrap();
            (
                path.clone(),
                (metadata.mode(), metadata.uid(), metadata.gid()),
            )
        })
        .collect();
    let mut prepared = false;
    let report = transaction::apply_observed(&tree.0, &request, |event| {
        if matches!(event, Event::Prepared) {
            prepared = true;
            assert_eq!(
                fs::metadata(tree.0.join(".origin-edit")).unwrap().mode() & 0o777,
                0o700
            );
            assert_eq!(
                fs::metadata(tree.0.join(".origin-edit/journal.json"))
                    .unwrap()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        Ok(())
    })
    .unwrap();
    assert!(prepared, "actual prepared journal was not observed");
    assert!(!report.pending_cleanup);
    for (path, old) in before {
        let metadata = fs::metadata(tree.0.join(&path)).unwrap();
        assert_eq!(
            (metadata.mode(), metadata.uid(), metadata.gid()),
            old,
            "source metadata changed: {path}"
        );
    }
    assert!(!tree.0.join(".origin-edit").exists());
    assert_eq!(
        project::load(tree.0.join("main.origin"))
            .unwrap()
            .run()
            .unwrap(),
        ["42"]
    );
}
