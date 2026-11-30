//! Source-authoritative checked rename disk transactions. Provisional tooling;
//! journaled writes preserve file objects and require cooperating source readers.
use crate::{
    diagnostic::{Diagnostic, Span},
    project::{self, ProjectDiagnostic, ProjectRenameRequest},
};
use serde::{
    Deserialize, Serialize,
    de::{self, MapAccess, Visitor},
};
use std::{collections::BTreeMap, fmt, path::Path};
mod disk;
mod reader;
pub(crate) use reader::SourceRead;
pub use reader::read_source;
pub const REQUEST_BYTES: usize = 64 * 1_048_576;
const SOURCE_BYTES: usize = 4 * 1_048_576;
fn fail(path: &str, code: &str, message: impl Into<String>) -> ProjectDiagnostic {
    ProjectDiagnostic {
        path: crate::analysis::label(path),
        source: String::new(),
        diagnostic: Box::new(Diagnostic::new(code, message, Span::new(0, 0))),
    }
}
fn source_map<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    bounded_map(d, 1_048_576, SOURCE_BYTES)
}
fn hex_map<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    bounded_map(d, 2 * 1_048_576, 2 * SOURCE_BYTES)
}
fn bounded_map<'de, D: serde::Deserializer<'de>>(
    d: D,
    max_value: usize,
    max_total: usize,
) -> Result<BTreeMap<String, String>, D::Error> {
    struct V {
        max_value: usize,
        max_total: usize,
    }
    impl<'de> Visitor<'de> for V {
        type Value = BTreeMap<String, String>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a bounded source map")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut values = BTreeMap::new();
            let mut bytes = 0usize;
            while let Some(key) = map.next_key::<String>()? {
                if values.len() >= 64 || key.len() > 1024 || values.contains_key(&key) {
                    return Err(de::Error::custom(
                        "source map entry/key capacity or duplicate",
                    ));
                }
                let value = map.next_value::<String>()?;
                bytes = bytes
                    .checked_add(value.len())
                    .ok_or_else(|| de::Error::custom("source map size overflow"))?;
                if value.len() > self.max_value || bytes > self.max_total {
                    return Err(de::Error::custom("source map byte capacity exceeded"));
                }
                values.insert(key, value);
            }
            Ok(values)
        }
    }
    d.deserialize_map(V {
        max_value,
        max_total,
    })
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    pub schema_version: String,
    pub compiler_version: String,
    pub entry: String,
    #[serde(deserialize_with = "source_map")]
    pub expected_sources: BTreeMap<String, String>,
    pub symbol_id: String,
    pub new_name: String,
    #[serde(deserialize_with = "source_map")]
    pub reviewed_sources: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Prepared,
    Committed,
    Restored,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub schema_version: String,
    pub state: State,
    pub request: ApplyRequest,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Rollback,
    Complete,
    DiscardPreparation,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryRequest {
    pub schema_version: String,
    pub action: Action,
    #[serde(deserialize_with = "explicit_journal")]
    pub expected_journal: Option<Journal>,
    #[serde(deserialize_with = "hex_map")]
    pub expected_current_hex: BTreeMap<String, String>,
}
fn explicit_journal<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Journal>, D::Error> {
    Option::<Journal>::deserialize(d)
}
#[derive(Debug, Serialize)]
pub struct Inspection {
    pub schema_version: String,
    pub journal: Option<Journal>,
    pub current_hex: BTreeMap<String, String>,
    pub suggested_recovery: RecoveryRequest,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub schema_version: String,
    pub entry: String,
    pub action: String,
    pub changed_files: Vec<String>,
    pub sources: BTreeMap<String, String>,
    pub pending_cleanup: bool,
    pub coordination: String,
    pub durability: String,
}
#[derive(Debug, Clone, Copy)]
pub enum Event<'a> {
    Prepared,
    BeforeWrite { path: &'a str },
    AfterTruncate { path: &'a str },
    AfterChunk { path: &'a str, written: usize },
    AfterSync { path: &'a str },
    Committed,
    RollbackStarted,
    Restored,
}
fn validate_request(request: &ApplyRequest) -> Result<(), ProjectDiagnostic> {
    if request.schema_version != crate::protocol::APPLY_SCHEMA
        || request.compiler_version != env!("CARGO_PKG_VERSION")
    {
        return Err(fail(
            &request.entry,
            "E0821",
            "unsupported apply schema/compiler version",
        ));
    }
    crate::analysis::module_path(&request.entry).map_err(|m| fail(&request.entry, "E0821", m))?;
    if request.symbol_id.len() > 2048 || !crate::lexer::is_identifier(&request.new_name) {
        return Err(fail(&request.entry, "E0821", "invalid rename symbol/name"));
    }
    for sources in [&request.expected_sources, &request.reviewed_sources] {
        let mut total = 0usize;
        if sources.is_empty() || sources.len() > 64 {
            return Err(fail(
                &request.entry,
                "E0821",
                "source map capacity exceeded",
            ));
        }
        for (path, source) in sources {
            if crate::stdlib::module(path).is_none() {
                crate::analysis::module_path(path).map_err(|m| fail(path, "E0821", m))?;
            }
            total = total
                .checked_add(source.len())
                .ok_or_else(|| fail(path, "E0821", "source bytes overflow"))?;
            if source.len() > 1_048_576 || total > SOURCE_BYTES {
                return Err(fail(path, "E0821", "source byte capacity exceeded"));
            }
        }
    }
    Ok(())
}
fn checked(request: &ApplyRequest) -> Result<project::ProjectRenamePreview, ProjectDiagnostic> {
    validate_request(request)?;
    let compilation = project::compile_project(&request.entry, &request.expected_sources)?;
    let preview = project::rename(
        &compilation,
        &ProjectRenameRequest {
            schema_version: crate::protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: request.expected_sources.clone(),
            symbol_id: request.symbol_id.clone(),
            new_name: request.new_name.clone(),
        },
    )?;
    if preview.new_sources != request.reviewed_sources {
        return Err(fail(
            &request.entry,
            "E0822",
            "reviewed sources do not match the checked rename",
        ));
    }
    Ok(preview)
}

/// Plan a disk rename against an already checked snapshot. Requires a separate
/// apply call, which rechecks the plan and compares the live files under locks.
pub fn plan_rename(
    compilation: &project::ProjectCompilation,
    symbol_id: &str,
    new_name: &str,
) -> Result<ApplyRequest, ProjectDiagnostic> {
    let rename = ProjectRenameRequest {
        schema_version: crate::protocol::PROJECT_RENAME_SCHEMA.into(),
        expected_sources: compilation.sources(),
        symbol_id: symbol_id.into(),
        new_name: new_name.into(),
    };
    let preview = project::rename(compilation, &rename)?;
    let request = ApplyRequest {
        schema_version: crate::protocol::APPLY_SCHEMA.into(),
        compiler_version: env!("CARGO_PKG_VERSION").into(),
        entry: compilation.entry().into(),
        expected_sources: preview.base_sources,
        reviewed_sources: preview.new_sources,
        symbol_id: rename.symbol_id,
        new_name: rename.new_name,
    };
    validate_request(&request)?;
    Ok(request)
}
fn changed(request: &ApplyRequest) -> Vec<String> {
    request
        .expected_sources
        .iter()
        .filter(|(path, before)| {
            crate::stdlib::module(path).is_none()
                && request.reviewed_sources.get(*path) != Some(*before)
        })
        .map(|(path, _)| path.clone())
        .collect()
}
fn report(request: &ApplyRequest, action: &str, pending_cleanup: bool) -> Report {
    Report {
        schema_version: crate::protocol::APPLY_RESULT_SCHEMA.into(),
        entry: request.entry.clone(),
        action: action.into(),
        changed_files: changed(request),
        sources: if action == "rollback" {
            request.expected_sources.clone()
        } else {
            request.reviewed_sources.clone()
        },
        pending_cleanup,
        coordination: "project_lease_and_file_locks".into(),
        durability: "file_sync_only".into(),
    }
}
pub fn apply(root: impl AsRef<Path>, request: &ApplyRequest) -> Result<Report, ProjectDiagnostic> {
    apply_observed(root, request, |_| Ok(()))
}
/// Trusted Rust observation hook. Source/JSON cannot install callbacks or faults.
pub fn apply_observed(
    root: impl AsRef<Path>,
    request: &ApplyRequest,
    mut observe: impl FnMut(Event<'_>) -> Result<(), String>,
) -> Result<Report, ProjectDiagnostic> {
    validate_request(request)?;
    let root = disk::Root::open(root.as_ref())?;
    let lease = root.lease()?;
    if root.pending()? {
        return Err(fail(
            &request.entry,
            "E0820",
            "pending project edit requires inspection/recovery",
        ));
    }
    let coordination = root.coordinate(&request.expected_sources)?;
    let mut files = disk::Files::acquire(&root, request, &request.expected_sources)?;
    let preview = checked(request)?;
    if files.sources()? != request.expected_sources {
        return Err(fail(
            &request.entry,
            "E0822",
            "disk sources differ from the reviewed base",
        ));
    }
    coordination.check()?;
    if changed(request).is_empty() {
        return Ok(report(request, "apply", false));
    }
    let mut transaction = root.begin()?;
    let mut journal = Journal {
        schema_version: crate::protocol::JOURNAL_SCHEMA.into(),
        state: State::Prepared,
        request: request.clone(),
    };
    transaction.publish(&journal)?;
    let result: Result<(), ProjectDiagnostic> = (|| {
        observe(Event::Prepared).map_err(|m| fail(&request.entry, "E0824", m))?;
        files.replace(&preview.new_sources, &mut observe)?;
        journal.state = State::Committed;
        transaction.publish(&journal)?;
        observe(Event::Committed).map_err(|m| fail(&request.entry, "E0824", m))?;
        Ok(())
    })();
    if let Err(mut primary) = result {
        let _ = observe(Event::RollbackStarted);
        let restored = files.replace(&request.expected_sources, &mut |_| Ok(()));
        let pending = if restored.is_ok() {
            journal.state = State::Restored;
            let _ = transaction.publish(&journal);
            let _ = observe(Event::Restored);
            transaction.cleanup().is_err()
        } else {
            true
        };
        if pending {
            primary.diagnostic.help = Some(
                "Project edit remains pending; inspect and recover it before reading source."
                    .into(),
            );
        }
        drop(files);
        drop(lease);
        return Err(primary);
    }
    let pending_cleanup = transaction.cleanup().is_err();
    drop(files);
    drop(lease);
    Ok(report(request, "apply", pending_cleanup))
}
pub fn inspect(root: impl AsRef<Path>) -> Result<Inspection, ProjectDiagnostic> {
    let root = disk::Root::open(root.as_ref())?;
    let _lease = root.lease()?;
    let transaction = root.existing()?;
    let journal = transaction.read_journal()?;
    let current_hex = if let Some(j) = &journal {
        validate_journal(j)?;
        let coordination = root.coordinate(&j.request.expected_sources)?;
        let bytes =
            disk::Files::acquire(&root, &j.request, &j.request.expected_sources)?.current_hex()?;
        coordination.check()?;
        bytes
    } else {
        root.coordinate(&BTreeMap::new())?.check()?;
        BTreeMap::new()
    };
    let action = match journal.as_ref().map(|j| j.state) {
        None => Action::DiscardPreparation,
        Some(State::Committed) => Action::Complete,
        Some(State::Prepared | State::Restored) => Action::Rollback,
    };
    Ok(Inspection {
        schema_version: crate::protocol::EDIT_INSPECTION_SCHEMA.into(),
        suggested_recovery: RecoveryRequest {
            schema_version: crate::protocol::RECOVERY_EDIT_SCHEMA.into(),
            action,
            expected_journal: journal.clone(),
            expected_current_hex: current_hex.clone(),
        },
        journal,
        current_hex,
    })
}
fn validate_journal(journal: &Journal) -> Result<(), ProjectDiagnostic> {
    if journal.schema_version != crate::protocol::JOURNAL_SCHEMA {
        return Err(fail("<edit>", "E0823", "unsupported edit journal"));
    }
    checked(&journal.request)?;
    Ok(())
}
pub fn recover(
    root: impl AsRef<Path>,
    request: &RecoveryRequest,
) -> Result<Option<Report>, ProjectDiagnostic> {
    if request.schema_version != crate::protocol::RECOVERY_EDIT_SCHEMA {
        return Err(fail("<edit>", "E0821", "unsupported recovery schema"));
    }
    let root = disk::Root::open(root.as_ref())?;
    let _lease = root.lease()?;
    let mut transaction = root.existing()?;
    let journal = transaction.read_journal()?;
    if journal != request.expected_journal {
        return Err(fail(
            "<edit>",
            "E0825",
            "journal changed after recovery inspection",
        ));
    }
    let Some(mut journal) = journal else {
        if request.action != Action::DiscardPreparation || !request.expected_current_hex.is_empty()
        {
            return Err(fail(
                "<edit>",
                "E0825",
                "control residue without a journal can only be discarded; source is preserved",
            ));
        }
        transaction.cleanup()?;
        return Ok(None);
    };
    validate_journal(&journal)?;
    if request.action == Action::DiscardPreparation {
        return Err(fail(
            "<edit>",
            "E0825",
            "prepared edit cannot be discarded without restoring/completing source",
        ));
    }
    let coordination = root.coordinate(&journal.request.expected_sources)?;
    let mut files =
        disk::Files::acquire(&root, &journal.request, &journal.request.expected_sources)?;
    if files.current_hex()? != request.expected_current_hex {
        return Err(fail(
            "<edit>",
            "E0825",
            "disk bytes changed after recovery inspection",
        ));
    }
    files.check_unchanged(&journal.request.expected_sources)?;
    coordination.check()?;
    let (target, action, state) = if request.action == Action::Rollback {
        (
            &journal.request.expected_sources,
            "rollback",
            State::Restored,
        )
    } else {
        (
            &journal.request.reviewed_sources,
            "complete",
            State::Committed,
        )
    };
    files.replace(target, &mut |_| Ok(()))?;
    journal.state = state;
    transaction.publish(&journal)?;
    let pending_cleanup = transaction.cleanup().is_err();
    Ok(Some(report(&journal.request, action, pending_cleanup)))
}
