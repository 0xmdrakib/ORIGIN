use super::*;
mod private;
use cap_std::fs::{Dir, OpenOptions};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, PathBuf},
};
pub(crate) const LOCK: &str = ".origin-edit.lock";
pub(crate) const CONTROL: &str = ".origin-edit";
const JOURNAL: &str = "journal.json";
const NEXT: &str = "journal.next";
fn io_error(path: &str, error: impl fmt::Display) -> ProjectDiagnostic {
    fail(
        path,
        "E0824",
        format!("edit filesystem operation failed: {error}"),
    )
}
pub(super) struct Root {
    dir: Dir,
    path: PathBuf,
}
pub(super) struct Lease {
    _file: File,
}
impl Drop for Lease {
    fn drop(&mut self) {
        // Unix fork can temporarily duplicate a close-on-exec descriptor.
        // Release the shared open-file-description lock before closing ours.
        let _ = self._file.unlock();
    }
}
pub(super) struct Transaction {
    root: Dir,
    dir: Option<Dir>,
}
fn is_link(metadata: &cap_std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use cap_std::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}
impl Root {
    pub fn open(path: &Path) -> Result<Self, ProjectDiagnostic> {
        let canonical = std::fs::canonicalize(path).map_err(|e| io_error("<edit>", e))?;
        let dir = Dir::open_ambient_dir(&canonical, cap_std::ambient_authority())
            .map_err(|e| io_error("<edit>", e))?;
        Ok(Self {
            dir,
            path: canonical,
        })
    }
    pub fn coordinate(
        &self,
        sources: &BTreeMap<String, String>,
    ) -> Result<SourceRead, ProjectDiagnostic> {
        let mut guard = SourceRead::excluding(&self.path)?;
        for path in sources
            .keys()
            .filter(|p| crate::stdlib::module(p).is_none())
        {
            self.regular(path)?;
            let full = self.path.join(path);
            guard.watch(full.parent().expect("relative source parent"))?;
        }
        Ok(guard)
    }
    fn regular(&self, path: &str) -> Result<(), ProjectDiagnostic> {
        let mut prefix = PathBuf::new();
        let components: Vec<_> = Path::new(path).components().collect();
        for (i, component) in components.iter().enumerate() {
            if !matches!(component, Component::Normal(_)) {
                return Err(fail(
                    path,
                    "E0821",
                    "edit path must be normalized and relative",
                ));
            }
            prefix.push(component.as_os_str());
            let metadata = self
                .dir
                .symlink_metadata(&prefix)
                .map_err(|e| io_error(path, e))?;
            if is_link(&metadata)
                || if i + 1 == components.len() {
                    !metadata.is_file()
                } else {
                    !metadata.is_dir()
                }
            {
                return Err(fail(
                    path,
                    "E0821",
                    "edit paths require regular files without link/reparse components",
                ));
            }
        }
        Ok(())
    }
    pub fn lease(&self) -> Result<Lease, ProjectDiagnostic> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        let file = match self.dir.open_with(LOCK, &options) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                self.regular(LOCK)?;
                let mut options = OpenOptions::new();
                options.read(true).write(true);
                self.dir
                    .open_with(LOCK, &options)
                    .map_err(|e| io_error(LOCK, e))?
            }
            Err(e) => return Err(io_error(LOCK, e)),
        }
        .into_std();
        file.try_lock().map_err(|e| {
            fail(
                "<edit>",
                "E0820",
                format!("project edit/read lease is busy or unavailable: {e}"),
            )
        })?;
        let lease = Lease { _file: file };
        lease._file.sync_all().map_err(|e| io_error(LOCK, e))?;
        Ok(lease)
    }
    pub fn pending(&self) -> Result<bool, ProjectDiagnostic> {
        match self.dir.symlink_metadata(CONTROL) {
            Ok(metadata) => {
                if is_link(&metadata) || !metadata.is_dir() {
                    return Err(fail(
                        "<edit>",
                        "E0823",
                        "edit control path is not an ordinary directory",
                    ));
                }
                Ok(true)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io_error(CONTROL, e)),
        }
    }
    pub fn begin(&self) -> Result<Transaction, ProjectDiagnostic> {
        let builder = cap_std::fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use cap_std::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        self.dir
            .create_dir_with(CONTROL, &builder)
            .map_err(|e| io_error(CONTROL, e))?;
        private::protect(&self.dir).map_err(|e| io_error(CONTROL, e))?;
        self.existing()
    }
    pub fn existing(&self) -> Result<Transaction, ProjectDiagnostic> {
        if !self.pending()? {
            return Err(fail("<edit>", "E0823", "no pending project edit"));
        }
        let dir = self
            .dir
            .open_dir(CONTROL)
            .map_err(|e| io_error(CONTROL, e))?;
        Ok(Transaction {
            root: self.dir.try_clone().map_err(|e| io_error(CONTROL, e))?,
            dir: Some(dir),
        })
    }
}
impl Transaction {
    fn directory(&self) -> Result<&Dir, ProjectDiagnostic> {
        self.dir
            .as_ref()
            .ok_or_else(|| fail("<edit>", "E0823", "edit control directory is closed"))
    }
    fn contents(&self) -> Result<Vec<String>, ProjectDiagnostic> {
        let dir = self.directory()?;
        let entries = dir.entries().map_err(|e| io_error(CONTROL, e))?;
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| io_error(CONTROL, e))?;
            let name = entry
                .file_name()
                .to_str()
                .ok_or_else(|| fail("<edit>", "E0823", "non-UTF-8 edit control entry"))?
                .to_owned();
            if !matches!(name.as_str(), JOURNAL | NEXT) || names.len() >= 2 {
                return Err(fail(
                    "<edit>",
                    "E0823",
                    "unexpected edit control entry; refusing cleanup",
                ));
            }
            let metadata = dir
                .symlink_metadata(&name)
                .map_err(|e| io_error(CONTROL, e))?;
            if is_link(&metadata) || !metadata.is_file() {
                return Err(fail(
                    "<edit>",
                    "E0823",
                    "edit control entries must be regular files",
                ));
            }
            names.push(name);
        }
        Ok(names)
    }
    pub fn publish(&mut self, journal: &Journal) -> Result<(), ProjectDiagnostic> {
        let names = self.contents()?;
        let dir = self.directory()?;
        if names.iter().any(|n| n == NEXT) {
            dir.remove_file(NEXT).map_err(|e| io_error(NEXT, e))?;
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = dir
            .open_with(NEXT, &options)
            .map_err(|e| io_error(NEXT, e))?;
        serde_json::to_writer(&mut file, journal).map_err(|e| io_error(NEXT, e))?;
        file.sync_all().map_err(|e| io_error(NEXT, e))?;
        drop(file);
        dir.rename(NEXT, dir, JOURNAL)
            .map_err(|e| io_error(JOURNAL, e))
    }
    pub fn read_journal(&self) -> Result<Option<Journal>, ProjectDiagnostic> {
        if !self.contents()?.iter().any(|n| n == JOURNAL) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        self.directory()?
            .open(JOURNAL)
            .map_err(|e| io_error(JOURNAL, e))?
            .take((REQUEST_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(|e| io_error(JOURNAL, e))?;
        if bytes.len() > REQUEST_BYTES {
            return Err(fail(
                "<edit>",
                "E0823",
                "edit journal exceeds input capacity",
            ));
        }
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| fail("<edit>", "E0823", format!("invalid edit journal: {e}")))
    }
    pub fn cleanup(&mut self) -> Result<(), ProjectDiagnostic> {
        let mut names = self.contents()?;
        names.sort_by_key(|name| name == JOURNAL);
        for name in names {
            self.directory()?
                .remove_file(name)
                .map_err(|e| io_error(CONTROL, e))?;
        }
        drop(self.dir.take());
        self.root
            .remove_dir(CONTROL)
            .map_err(|e| io_error(CONTROL, e))
    }
}
struct Item {
    file: File,
    changed: bool,
}
impl Drop for Item {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}
pub(super) struct Files {
    items: BTreeMap<String, Item>,
    standard: BTreeMap<String, String>,
}

fn only_one_link(file: &File) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        file.metadata().map(|m| m.nlink() == 1)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
        };
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: the borrowed File keeps a valid synchronous handle alive;
        // success initializes the caller-owned fixed-size output structure.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), info.as_mut_ptr()) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the successful native call above initialized every field.
        Ok(unsafe { info.assume_init() }.nNumberOfLinks == 1)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = file;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "file identity checking unsupported",
        ))
    }
}
fn bytes(file: &mut File, path: &str) -> Result<Vec<u8>, ProjectDiagnostic> {
    file.seek(SeekFrom::Start(0))
        .map_err(|e| io_error(path, e))?;
    let mut bytes = Vec::new();
    file.take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(path, e))?;
    if bytes.len() > 1_048_576 {
        return Err(fail(path, "E0821", "edit source exceeds 1 MiB"));
    }
    Ok(bytes)
}
fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        result.push(DIGITS[(b >> 4) as usize] as char);
        result.push(DIGITS[(b & 15) as usize] as char);
    }
    result
}
impl Files {
    pub fn acquire(
        root: &Root,
        request: &ApplyRequest,
        sources: &BTreeMap<String, String>,
    ) -> Result<Self, ProjectDiagnostic> {
        let mut items = BTreeMap::new();
        let mut standard = BTreeMap::new();
        for (path, before) in sources {
            if crate::stdlib::module(path).is_some() {
                standard.insert(path.clone(), before.clone());
                continue;
            }
            root.regular(path)?;
            let changed = request.reviewed_sources.get(path) != Some(before);
            let mut options = OpenOptions::new();
            options.read(true).write(changed);
            #[cfg(windows)]
            {
                use cap_std::fs::OpenOptionsExt;
                options.share_mode(0);
            }
            let file = root
                .dir
                .open_with(path, &options)
                .map_err(|e| io_error(path, e))?
                .into_std();
            if !file.metadata().map_err(|e| io_error(path, e))?.is_file() {
                return Err(fail(path, "E0821", "edit source must be a regular file"));
            }
            if changed && !only_one_link(&file).map_err(|e| io_error(path, e))? {
                return Err(fail(
                    path,
                    "E0821",
                    "changed edit source must not have hard-link aliases",
                ));
            }
            file.try_lock().map_err(|e| {
                fail(
                    path,
                    "E0820",
                    format!("source edit lease is busy or unavailable: {e}"),
                )
            })?;
            items.insert(path.clone(), Item { file, changed });
        }
        Ok(Self { items, standard })
    }
    pub fn sources(&mut self) -> Result<BTreeMap<String, String>, ProjectDiagnostic> {
        let mut result = self.standard.clone();
        for (path, item) in &mut self.items {
            let text = String::from_utf8(bytes(&mut item.file, path)?)
                .map_err(|_| fail(path, "E0822", "disk source is not UTF-8"))?;
            result.insert(path.clone(), text);
        }
        Ok(result)
    }
    pub fn current_hex(&mut self) -> Result<BTreeMap<String, String>, ProjectDiagnostic> {
        self.items
            .iter_mut()
            .map(|(path, item)| {
                bytes(&mut item.file, path).map(|bytes| (path.clone(), hex(&bytes)))
            })
            .collect()
    }
    pub fn check_unchanged(
        &mut self,
        base: &BTreeMap<String, String>,
    ) -> Result<(), ProjectDiagnostic> {
        for (path, item) in &mut self.items {
            if !item.changed && bytes(&mut item.file, path)? != base[path].as_bytes() {
                return Err(fail(
                    path,
                    "E0825",
                    "unchanged dependency differs from the transaction base; preserving independent edits",
                ));
            }
        }
        Ok(())
    }
    pub fn replace(
        &mut self,
        target: &BTreeMap<String, String>,
        observe: &mut impl FnMut(Event<'_>) -> Result<(), String>,
    ) -> Result<(), ProjectDiagnostic> {
        for (path, item) in &mut self.items {
            if !item.changed {
                continue;
            }
            let text = target
                .get(path)
                .ok_or_else(|| fail(path, "E0821", "edit target snapshot missing source"))?;
            let notify = |event, observe: &mut dyn FnMut(Event<'_>) -> Result<(), String>| {
                observe(event).map_err(|m| fail(path, "E0824", m))
            };
            notify(Event::BeforeWrite { path }, observe)?;
            item.file
                .seek(SeekFrom::Start(0))
                .map_err(|e| io_error(path, e))?;
            item.file.set_len(0).map_err(|e| io_error(path, e))?;
            notify(Event::AfterTruncate { path }, observe)?;
            let mut written = 0;
            for chunk in text.as_bytes().chunks(4096) {
                item.file.write_all(chunk).map_err(|e| io_error(path, e))?;
                written += chunk.len();
                notify(Event::AfterChunk { path, written }, observe)?;
            }
            item.file.sync_all().map_err(|e| io_error(path, e))?;
            notify(Event::AfterSync { path }, observe)?;
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod lease_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn release_with_duplicate<G>(guard: impl FnOnce(File) -> G) {
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/transaction-lease-tests");
        std::fs::create_dir_all(&parent).unwrap();
        let path = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.try_lock().unwrap();
        let inherited = file.try_clone().unwrap();
        let guard = guard(file);
        let contender = File::options().read(true).write(true).open(&path).unwrap();
        assert!(contender.try_lock().is_err());
        drop(guard);
        assert!(contender.try_lock().is_ok());
        drop(contender);
        drop(inherited);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn coordinator_lease_releases_before_inherited_descriptors_close() {
        release_with_duplicate(|file| Lease { _file: file });
    }

    #[test]
    fn source_lease_releases_before_inherited_descriptors_close() {
        release_with_duplicate(|file| Item {
            file,
            changed: true,
        });
    }
}
