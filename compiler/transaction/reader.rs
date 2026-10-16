//! Cooperating snapshots retain source locks until every reached file is read.
//! Missing coordinator files are watched, so a first transaction cannot race a
//! snapshot which started before its persistent coordinator existed.
use super::*;
use std::{
    fs::{self, File},
    io::Read,
    path::PathBuf,
};
#[derive(Debug, Default)]
pub(crate) struct SourceRead {
    leases: BTreeMap<PathBuf, Option<File>>,
    files: BTreeMap<PathBuf, File>,
    fault: Option<(String, String)>,
    exclusive_root: Option<PathBuf>,
}
impl Drop for SourceRead {
    fn drop(&mut self) {
        for file in self.leases.values().flatten().chain(self.files.values()) {
            let _ = file.unlock();
        }
    }
}
impl SourceRead {
    pub fn new(root: &Path) -> Result<Self, ProjectDiagnostic> {
        let mut value = Self::default();
        value.watch(root)?;
        Ok(value)
    }
    pub fn excluding(root: &Path) -> Result<Self, ProjectDiagnostic> {
        let mut value = Self {
            leases: BTreeMap::new(),
            files: BTreeMap::new(),
            fault: None,
            exclusive_root: Some(root.to_owned()),
        };
        value.watch(root)?;
        Ok(value)
    }
    fn busy(path: &Path, message: impl Into<String>) -> ProjectDiagnostic {
        fail(&path.display().to_string(), "E0820", message)
    }
    pub fn watch(&mut self, directory: &Path) -> Result<(), ProjectDiagnostic> {
        let result = self.watch_inner(directory);
        if let Err(error) = &result {
            self.fault = Some((error.path.clone(), error.diagnostic.message.clone()));
        }
        result
    }
    fn watch_inner(&mut self, directory: &Path) -> Result<(), ProjectDiagnostic> {
        for parent in directory.ancestors() {
            if self.exclusive_root.as_deref() == Some(parent) {
                continue;
            }
            let path = parent.join(disk::LOCK);
            if let std::collections::btree_map::Entry::Vacant(entry) =
                self.leases.entry(path.clone())
            {
                let lease = match fs::symlink_metadata(&path) {
                    Ok(metadata) => {
                        if !metadata.is_file() || metadata.file_type().is_symlink() {
                            return Err(Self::busy(&path, "invalid source coordinator"));
                        }
                        #[cfg(windows)]
                        {
                            use std::os::windows::fs::MetadataExt;
                            if metadata.file_attributes() & 0x400 != 0 {
                                return Err(Self::busy(
                                    &path,
                                    "source coordinator is a reparse point",
                                ));
                            }
                        }
                        let file = open_regular(&path).map_err(|e| {
                            Self::busy(&path, format!("cannot open source coordinator: {e}"))
                        })?;
                        file.try_lock_shared().map_err(|e| {
                            Self::busy(&path, format!("source edit/read lease is busy: {e}"))
                        })?;
                        Some(file)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(e) => {
                        return Err(Self::busy(
                            &path,
                            format!("cannot inspect source coordinator: {e}"),
                        ));
                    }
                };
                entry.insert(lease);
            }
            Self::no_pending(parent)?;
        }
        Ok(())
    }
    fn no_pending(directory: &Path) -> Result<(), ProjectDiagnostic> {
        match fs::symlink_metadata(directory.join(disk::CONTROL)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(Self::busy(
                directory,
                "pending or inaccessible project edit requires inspection/recovery",
            )),
        }
    }
    pub fn read(&mut self, path: &Path) -> Result<String, String> {
        if let Err(error) = self.watch(path.parent().unwrap_or(path)) {
            self.fault = Some((error.path, error.diagnostic.message.clone()));
            return Err(error.diagnostic.message);
        }
        let file = open_regular(path).map_err(|e| e.to_string())?;
        if let Err(e) = file.try_lock_shared() {
            let message = format!("source edit lease is busy or unavailable: {e}");
            self.fault = Some((path.display().to_string(), message.clone()));
            return Err(message);
        }
        if let Some(previous) = self.files.insert(path.to_owned(), file) {
            let _ = previous.unlock();
        }
        let file = self.files.get_mut(path).expect("retained source lease");
        let mut bytes = Vec::new();
        file.take(1_048_577)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 1_048_576 {
            return Err("source exceeds prototype limit (1 MiB)".into());
        }
        String::from_utf8(bytes).map_err(|_| "source is not UTF-8".into())
    }
    pub fn check(&self) -> Result<(), ProjectDiagnostic> {
        if let Some((path, message)) = &self.fault {
            return Err(fail(path, "E0820", message));
        }
        for (path, lease) in &self.leases {
            if lease.is_none()
                && !matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            {
                return Err(Self::busy(
                    path,
                    "source coordinator appeared during snapshot; retry the read",
                ));
            }
            Self::no_pending(path.parent().expect("coordinator parent"))?;
        }
        Ok(())
    }
}
fn open_regular(path: &Path) -> std::io::Result<File> {
    if !fs::metadata(path)?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "source/coordinator is not a regular file",
        ));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A concurrent swap to a FIFO must not block the regular-file check.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "opened source/coordinator is not a regular file",
        ));
    }
    Ok(file)
}
/// Read one complete source snapshot, refusing concurrent or pending disk edits.
pub fn read_source(path: impl AsRef<Path>) -> Result<String, Diagnostic> {
    let path = std::fs::canonicalize(path).map_err(|e| {
        Diagnostic::new(
            "E0900",
            format!("cannot locate source: {e}"),
            Span::new(0, 0),
        )
    })?;
    let mut reader = SourceRead::new(path.parent().expect("canonical source parent"))
        .map_err(|e| *e.diagnostic)?;
    let result = reader.read(&path);
    reader.check().map_err(|e| *e.diagnostic)?;
    result
        .map_err(|e| Diagnostic::new("E0900", format!("cannot read source: {e}"), Span::new(0, 0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Tree(PathBuf);
    impl Tree {
        fn new() -> Self {
            let parent =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/source-lock-tests");
            fs::create_dir_all(&parent).unwrap();
            let path = parent.join(format!(
                "case-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(fs::canonicalize(path).unwrap())
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let parent = fs::canonicalize(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/source-lock-tests"),
            )
            .unwrap();
            assert!(
                self.0.starts_with(&parent)
                    && self.0 != parent
                    && self
                        .0
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .starts_with("case-")
            );
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    #[test]
    fn first_coordinator_appearance_invalidates_an_existing_snapshot() {
        let tree = Tree::new();
        let reader = SourceRead::new(&tree.0).unwrap();
        let root = disk::Root::open(&tree.0).unwrap();
        let lease = root.lease().unwrap();
        drop(lease);
        assert_eq!(reader.check().unwrap_err().diagnostic.code, "E0820");
        drop(reader);
        let reader = SourceRead::new(&tree.0).unwrap();
        assert_eq!(root.lease().err().unwrap().diagnostic.code, "E0820");
        #[cfg(unix)]
        let inherited = reader.leases[&tree.0.join(disk::LOCK)]
            .as_ref()
            .unwrap()
            .try_clone()
            .unwrap();
        drop(reader);
        assert!(root.lease().is_ok());
        #[cfg(unix)]
        drop(inherited);
    }
    #[test]
    fn source_locks_survive_until_the_complete_snapshot_is_released() {
        let tree = Tree::new();
        let path = tree.0.join("main.origin");
        fs::write(&path, "print(42);").unwrap();
        let mut reader = SourceRead::new(&tree.0).unwrap();
        assert_eq!(reader.read(&path).unwrap(), "print(42);");
        reader.check().unwrap();
        let writer = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        assert!(writer.try_lock().is_err());
        #[cfg(unix)]
        let inherited = reader.files[&path].try_clone().unwrap();
        drop(reader);
        assert!(writer.try_lock().is_ok());
        #[cfg(unix)]
        drop(inherited);
    }
    #[test]
    fn pending_edit_in_a_reached_nested_directory_rejects_source() {
        let tree = Tree::new();
        let nested = tree.0.join("nested");
        fs::create_dir(&nested).unwrap();
        fs::write(nested.join("lib.origin"), "fn value()->Int{return 42;}").unwrap();
        fs::write(
            tree.0.join("main.origin"),
            "import \"nested/lib.origin\" as lib;print(lib.value());",
        )
        .unwrap();
        fs::create_dir(nested.join(disk::CONTROL)).unwrap();
        assert_eq!(
            project::load(tree.0.join("main.origin"))
                .unwrap_err()
                .diagnostic
                .code,
            "E0820"
        );
    }
}
