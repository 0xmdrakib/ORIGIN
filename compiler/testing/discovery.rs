use super::*;
use std::{collections::BTreeSet, fs};
fn link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}
pub(super) fn discover(
    requested: &Path,
    limits: Limits,
    workspace_only: bool,
) -> Result<(PathBuf, Vec<String>, usize), ProjectDiagnostic> {
    let root = fs::canonicalize(requested)
        .map_err(|e| error("<tests>", "E0810", format!("cannot open test root: {e}")))?;
    if !root.is_dir() {
        return Err(error(
            "<tests>",
            "E0810",
            "test root must be an existing directory",
        ));
    }
    let mut pending = vec![root.clone()];
    let mut tests = Vec::new();
    let mut folded = BTreeSet::new();
    let mut entries = 0;
    while let Some(directory) = pending.pop() {
        if workspace_only && directory != root {
            let manifest = directory.join(crate::workspace::MANIFEST_NAME);
            match fs::symlink_metadata(&manifest) {
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(error(
                        "<tests>",
                        "E0810",
                        format!(
                            "cannot inspect nested project boundary {}: {e}",
                            manifest.display()
                        ),
                    ));
                }
            }
        }
        let children = fs::read_dir(&directory)
            .map_err(|e| error("<tests>", "E0810", format!("cannot discover tests: {e}")))?;
        for child in children {
            entries += 1;
            if entries > limits.entries {
                return Err(error(
                    "<tests>",
                    "E0811",
                    "test discovery entry capacity exceeded",
                ));
            }
            let child = child.map_err(|e| {
                error(
                    "<tests>",
                    "E0810",
                    format!("cannot inspect test entry: {e}"),
                )
            })?;
            let path = child.path();
            let metadata = fs::symlink_metadata(&path).map_err(|e| {
                error(
                    "<tests>",
                    "E0810",
                    format!("cannot inspect test entry: {e}"),
                )
            })?;
            let name = child.file_name();
            let name = name.to_str().ok_or_else(|| {
                error(
                    "<tests>",
                    "E0810",
                    "test discovery requires UTF-8 filenames",
                )
            })?;
            if metadata.is_dir()
                && (name.starts_with('.')
                    || matches!(name, "target" | "artifacts" | "node_modules"))
            {
                continue;
            }
            let relative = path
                .strip_prefix(&root)
                .expect("directory children remain under lexical root")
                .components()
                .map(|c| {
                    c.as_os_str()
                        .to_str()
                        .ok_or_else(|| error("<tests>", "E0810", "test path is not UTF-8"))
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("/");
            if link(&metadata) {
                return Err(error(
                    &relative,
                    "E0810",
                    "test discovery rejects symlink/reparse entries",
                ));
            }
            if relative.len() > crate::analysis::MODULE_PATH_BYTES
                || relative.split('/').count() > crate::analysis::MODULE_COMPONENTS
            {
                return Err(error(
                    &relative,
                    "E0811",
                    "test discovery path capacity exceeded",
                ));
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if name.ends_with(".test.origin") {
                if !metadata.is_file() {
                    return Err(error(
                        &relative,
                        "E0810",
                        "test entry must be a regular file",
                    ));
                }
                crate::analysis::module_path(&relative)
                    .map_err(|m| error(&relative, "E0810", m))?;
                if !folded.insert(relative.to_ascii_lowercase()) {
                    return Err(error(
                        &relative,
                        "E0810",
                        "test paths differ only in letter case",
                    ));
                }
                if tests.len() >= limits.tests {
                    return Err(error(&relative, "E0811", "test case capacity exceeded"));
                }
                tests.push(relative);
            }
        }
    }
    tests.sort();
    if tests.is_empty() {
        return Err(error("<tests>", "E0813", "no .test.origin files found"));
    }
    Ok((root, tests, entries))
}
