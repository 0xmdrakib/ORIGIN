//! Local project configuration and nearest-manifest discovery for native tools.
use crate::{
    diagnostic::{Diagnostic, Span},
    project::{self, ProjectCompilation, ProjectDiagnostic},
    protocol::PROJECT_MANIFEST_SCHEMA,
    transaction,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

pub const MANIFEST_NAME: &str = "origin.json";
const MANIFEST_BYTES: usize = 16 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: String,
    entry: String,
}

#[derive(Debug)]
pub struct Workspace {
    root: PathBuf,
    manifest: Manifest,
}

impl Workspace {
    /// Resolve from the physical starting directory. A malformed or unreadable
    /// nearer manifest is an error, so it cannot select a different project.
    pub fn discover(start: &Path) -> Result<Self, ProjectDiagnostic> {
        let start = fs::canonicalize(start).map_err(|error| {
            diagnostic(
                start,
                "E0900",
                format!("cannot resolve the working directory: {error}"),
            )
        })?;
        for root in start.ancestors() {
            let path = root.join(MANIFEST_NAME);
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(diagnostic(
                        &path,
                        "E0511",
                        format!("cannot inspect project manifest: {error}"),
                    ));
                }
            };
            if !metadata.is_file() || is_redirect(&metadata) {
                return Err(diagnostic(
                    &path,
                    "E0511",
                    "project manifest must be a regular file without links",
                ));
            }
            if metadata.len() > MANIFEST_BYTES as u64 {
                return Err(oversized(&path));
            }
            let source = transaction::read_source(&path).map_err(|error| ProjectDiagnostic {
                path: diagnostic_path(&path),
                source: String::new(),
                diagnostic: Box::new(error),
            })?;
            if source.len() > MANIFEST_BYTES {
                return Err(oversized(&path));
            }
            let manifest: Manifest = serde_json::from_str(&source).map_err(|error| {
                diagnostic(&path, "E0511", format!("invalid project manifest: {error}"))
            })?;
            if manifest.schema_version != PROJECT_MANIFEST_SCHEMA {
                return Err(diagnostic(
                    &path,
                    "E0511",
                    format!("expected schema version {PROJECT_MANIFEST_SCHEMA}"),
                ));
            }
            crate::analysis::module_path(&manifest.entry).map_err(|error| {
                diagnostic(&path, "E0511", format!("invalid project entry: {error}"))
            })?;
            return Ok(Self {
                root: root.into(),
                manifest,
            });
        }
        Err(diagnostic(
            &start,
            "E0510",
            "no origin.json found here or in a parent; run inside an ORIGIN project or provide an explicit path",
        ))
    }

    pub fn entry(&self) -> &str {
        &self.manifest.entry
    }

    pub fn compile(&self) -> Result<ProjectCompilation, ProjectDiagnostic> {
        project::load_with_overlays(&self.root, &self.manifest.entry, &BTreeMap::new())
    }

    pub fn prepare_tests(&self) -> Result<crate::testing::PreparedSuite, ProjectDiagnostic> {
        crate::testing::prepare_workspace(&self.root)
    }
}

fn is_redirect(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn diagnostic_path(path: &Path) -> String {
    crate::analysis::label(&path.to_string_lossy())
}

fn diagnostic(path: &Path, code: &str, message: impl Into<String>) -> ProjectDiagnostic {
    ProjectDiagnostic {
        path: diagnostic_path(path),
        source: String::new(),
        diagnostic: Box::new(Diagnostic::new(code, message, Span::new(0, 0))),
    }
}

fn oversized(path: &Path) -> ProjectDiagnostic {
    diagnostic(path, "E0511", "project manifest exceeds the 16 KiB limit")
}
