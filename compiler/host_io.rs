//! Experimental synchronous host policy. Passed FS authority uses directory
//! handles; legacy ambient IO retains canonical-path limitations. Neither is
//! an OS process sandbox or a content snapshot.
use serde::Serialize;
#[cfg(feature = "native-host")]
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
};
use std::{
    io::{self, Read, Write},
    sync::Arc,
};
mod memory;
mod storage;
pub use memory::{MemoryDirectory, MemoryLimits, MemorySnapshot, MemoryVolume};
use storage::Directory;

const PATH_LIMIT: usize = 4096;
const FILE_LIMIT: u64 = 1_048_576;
const BYTE_LIMIT: u64 = 8 * FILE_LIMIT;
const OPERATION_LIMIT: u32 = 256;
const AUTHORITY_LIMIT: u32 = 256;
mod resources;
pub use resources::{
    CloseReason, ReadHandle, ResourceEvent, ResourceOperation, ResourceReport, TextLine,
    WriteClose, WriteFinalization, WriteHandle, WriteStatus,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IoError {
    AuthorityDenied,
    InvalidPath,
    NotFound,
    AlreadyExists,
    PermissionDenied,
    InvalidUtf8,
    TooLarge,
    LimitReached,
    System { code: i64 },
}
impl From<io::Error> for IoError {
    fn from(error: io::Error) -> Self {
        if let Some(error) = storage::classify(&error) {
            return error;
        }
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::InvalidInput
            | io::ErrorKind::IsADirectory
            | io::ErrorKind::NotADirectory => Self::InvalidPath,
            _ => Self::System {
                code: error.raw_os_error().map_or(-1, i64::from),
            },
        }
    }
}
impl IoError {
    pub(crate) fn variant(&self) -> &'static str {
        match self {
            Self::AuthorityDenied => "AuthorityDenied",
            Self::InvalidPath => "InvalidPath",
            Self::NotFound => "NotFound",
            Self::AlreadyExists => "AlreadyExists",
            Self::PermissionDenied => "PermissionDenied",
            Self::InvalidUtf8 => "InvalidUtf8",
            Self::TooLarge => "TooLarge",
            Self::LimitReached => "LimitReached",
            Self::System { .. } => "System",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IoWriteFailure {
    pub error: IoError,
    pub created: bool,
    pub bytes: u64,
}
impl From<IoError> for IoWriteFailure {
    fn from(error: IoError) -> Self {
        Self {
            error,
            created: false,
            bytes: 0,
        }
    }
}

/// Hosts may lower these bounds, not remove the interpreter's IO limits.
#[derive(Debug, Clone, Copy)]
pub struct IoLimits {
    pub operations: u32,
    pub authority_operations: u32,
    pub resources: u32,
    pub file_bytes: u64,
    pub read_bytes: u64,
    pub write_bytes: u64,
}
impl Default for IoLimits {
    fn default() -> Self {
        Self {
            operations: OPERATION_LIMIT,
            authority_operations: AUTHORITY_LIMIT,
            resources: resources::RESOURCE_LIMIT,
            file_bytes: FILE_LIMIT,
            read_bytes: BYTE_LIMIT,
            write_bytes: BYTE_LIMIT,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IoOperation {
    ReadText,
    WriteTextNew,
    OpenRead,
    ReadLine,
    OpenWrite,
    WriteText,
    FinishWrite,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IoOutcome {
    Ok,
    Error { error: IoError },
}
#[derive(Debug, Clone, Serialize)]
pub struct IoEvent {
    pub sequence: u64,
    pub authority_scope: Option<u32>,
    pub resource: Option<u32>,
    pub operation: IoOperation,
    pub path: String,
    pub path_truncated: bool,
    pub path_bytes: u64,
    pub outcome: IoOutcome,
    pub transferred_bytes: u64,
    /// A new file was opened successfully, even if a later write/sync failed.
    pub created: bool,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IoPolicy {
    #[default]
    AmbientCompatible,
    ExplicitAuthority,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityKind {
    Read,
    Create,
}
/// Unforgeable through safe public APIs. Clone delegates the same bounded
/// authority; it does not mint a larger scope or reset any host budget.
#[derive(Clone)]
pub struct Capability {
    issuer: Arc<()>,
    epoch: Arc<()>,
    root: Arc<Directory>,
    kind: AuthorityKind,
    scope: u32,
}
impl std::fmt::Debug for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capability")
            .field("kind", &self.kind)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Capability {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.issuer, &other.issuer)
            && Arc::ptr_eq(&self.epoch, &other.epoch)
            && self.scope == other.scope
            && self.kind == other.kind
    }
}
impl Eq for Capability {}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityOperation {
    AcquireRead,
    AcquireCreate,
    NarrowRead,
    NarrowCreate,
    RevokeAll,
}
#[derive(Debug, Clone, Serialize)]
pub struct AuthorityEvent {
    pub sequence: u64,
    pub operation: AuthorityOperation,
    pub scope: Option<u32>,
    pub parent: Option<u32>,
    pub path: String,
    pub path_bytes: u64,
    pub path_truncated: bool,
    pub outcome: IoOutcome,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct AuthorityReport {
    pub attempted_operations: u64,
    pub unrecorded_limit_rejections: u64,
    pub revocations: u64,
    pub events: Vec<AuthorityEvent>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopedIoBoundary {
    #[cfg_attr(feature = "native-host", default)]
    DirectoryHandles,
    #[cfg_attr(not(feature = "native-host"), default)]
    VirtualDirectories,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct IoReport {
    pub scoped_boundary: ScopedIoBoundary,
    pub policy: IoPolicy,
    pub authority: AuthorityReport,
    pub resources: ResourceReport,
    pub attempted_operations: u64,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub unrecorded_limit_rejections: u64,
    pub events: Vec<IoEvent>,
}

#[derive(Debug, Default)]
pub struct IoHost {
    #[cfg(feature = "native-host")]
    read_root: Option<PathBuf>,
    #[cfg(feature = "native-host")]
    create_root: Option<PathBuf>,
    read_directory: Option<Arc<Directory>>,
    create_directory: Option<Arc<Directory>>,
    limits: IoLimits,
    report: IoReport,
    issuer: Arc<()>,
    epoch: Arc<()>,
    next_scope: u32,
    sequence: u64,
    resources: resources::ResourceTable,
}
impl IoHost {
    /// Fresh test authority/resources, retaining the configured pinned roots.
    #[cfg(any(feature = "native-host", test))]
    pub(crate) fn fresh_grants(&self) -> Self {
        let mut report = IoReport::default();
        report.policy = self.report.policy;
        report.scoped_boundary = self.report.scoped_boundary;
        Self {
            #[cfg(feature = "native-host")]
            read_root: self.read_root.clone(),
            #[cfg(feature = "native-host")]
            create_root: self.create_root.clone(),
            read_directory: self.read_directory.clone(),
            create_directory: self.create_directory.clone(),
            limits: self.limits,
            report,
            issuer: Arc::new(()),
            epoch: Arc::new(()),
            next_scope: 0,
            sequence: 0,
            resources: resources::ResourceTable::default(),
        }
    }
    #[cfg(feature = "native-host")]
    pub fn new(read_root: Option<&Path>, create_root: Option<&Path>) -> io::Result<Self> {
        Self::with_limits(read_root, create_root, IoLimits::default())
    }
    fn validate_limits(limits: IoLimits) -> io::Result<()> {
        if limits.resources > resources::RESOURCE_LIMIT
            || limits.authority_operations > AUTHORITY_LIMIT
            || limits.operations > OPERATION_LIMIT
            || limits.file_bytes > FILE_LIMIT
            || limits.read_bytes > BYTE_LIMIT
            || limits.write_bytes > BYTE_LIMIT
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "IO limits may only lower the default bounds",
            ));
        }
        Ok(())
    }
    /// Configure trusted virtual directory grants. Clones retain the same
    /// volume; authority/resource identities and IO budgets belong to this host.
    pub fn with_memory(
        read: Option<MemoryDirectory>,
        create: Option<MemoryDirectory>,
        limits: IoLimits,
        policy: IoPolicy,
    ) -> io::Result<Self> {
        Self::validate_limits(limits)?;
        Ok(Self {
            #[cfg(feature = "native-host")]
            read_root: None,
            #[cfg(feature = "native-host")]
            create_root: None,
            read_directory: read.map(|root| Arc::new(Directory::Memory(root))),
            create_directory: create.map(|root| Arc::new(Directory::Memory(root))),
            limits,
            report: IoReport {
                policy,
                scoped_boundary: ScopedIoBoundary::VirtualDirectories,
                ..IoReport::default()
            },
            issuer: Arc::new(()),
            epoch: Arc::new(()),
            next_scope: 0,
            sequence: 0,
            resources: resources::ResourceTable::default(),
        })
    }
    #[cfg(feature = "native-host")]
    pub fn with_limits(
        read_root: Option<&Path>,
        create_root: Option<&Path>,
        limits: IoLimits,
    ) -> io::Result<Self> {
        Self::validate_limits(limits)?;
        let canonical = |path: &Path| -> io::Result<PathBuf> {
            let path = fs::canonicalize(path)?;
            if !path.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "IO grant root must be an existing directory",
                ));
            }
            Ok(path)
        };
        let read_root = read_root.map(canonical).transpose()?;
        let create_root = create_root.map(canonical).transpose()?;
        // Trusted configuration acquires ambient roots once. Source paths after
        // this boundary use only directory-relative capability operations.
        let directory = |path: &PathBuf| {
            cap_std::fs::Dir::open_ambient_dir(path, cap_std::ambient_authority())
                .map(|root| Arc::new(Directory::Native(root)))
        };
        let read_directory = read_root.as_ref().map(directory).transpose()?;
        let create_directory = create_root.as_ref().map(directory).transpose()?;
        Ok(Self {
            read_root,
            create_root,
            read_directory,
            create_directory,
            limits,
            report: IoReport::default(),
            issuer: Arc::new(()),
            epoch: Arc::new(()),
            next_scope: 0,
            sequence: 0,
            resources: resources::ResourceTable::default(),
        })
    }
    #[cfg(feature = "native-host")]
    pub fn new_explicit(read_root: Option<&Path>, create_root: Option<&Path>) -> io::Result<Self> {
        Self::with_explicit_limits(read_root, create_root, IoLimits::default())
    }
    #[cfg(feature = "native-host")]
    pub fn with_explicit_limits(
        read_root: Option<&Path>,
        create_root: Option<&Path>,
        limits: IoLimits,
    ) -> io::Result<Self> {
        let mut host = Self::with_limits(read_root, create_root, limits)?;
        host.report.policy = IoPolicy::ExplicitAuthority;
        Ok(host)
    }
    fn begin_authority(&mut self) -> Result<(), IoError> {
        self.sequence = self.sequence.saturating_add(1);
        self.report.authority.attempted_operations =
            self.report.authority.attempted_operations.saturating_add(1);
        if self.report.authority.events.len() >= self.limits.authority_operations as usize {
            self.report.authority.unrecorded_limit_rejections = self
                .report
                .authority
                .unrecorded_limit_rejections
                .saturating_add(1);
            return Err(IoError::LimitReached);
        }
        Ok(())
    }
    fn record_authority(
        &mut self,
        operation: AuthorityOperation,
        parent: Option<u32>,
        path: &str,
        result: &Result<Capability, IoError>,
    ) {
        let mut end = path.len().min(PATH_LIMIT);
        while !path.is_char_boundary(end) {
            end -= 1;
        }
        self.report.authority.events.push(AuthorityEvent {
            sequence: self.sequence,
            operation,
            parent,
            scope: result.as_ref().ok().map(|cap| cap.scope),
            path: path[..end].into(),
            path_bytes: path.len() as u64,
            path_truncated: end != path.len(),
            outcome: match result {
                Ok(_) => IoOutcome::Ok,
                Err(error) => IoOutcome::Error {
                    error: error.clone(),
                },
            },
        });
    }
    fn mint(&mut self, kind: AuthorityKind, root: Arc<Directory>) -> Result<Capability, IoError> {
        self.next_scope = self
            .next_scope
            .checked_add(1)
            .ok_or(IoError::LimitReached)?;
        Ok(Capability {
            issuer: self.issuer.clone(),
            epoch: self.epoch.clone(),
            root,
            kind,
            scope: self.next_scope,
        })
    }
    fn scope_label(&self, cap: &Capability) -> Option<u32> {
        Arc::ptr_eq(&cap.issuer, &self.issuer).then_some(cap.scope)
    }
    fn validate_capability(&self, cap: &Capability, kind: AuthorityKind) -> Result<(), IoError> {
        if !Arc::ptr_eq(&cap.issuer, &self.issuer)
            || !Arc::ptr_eq(&cap.epoch, &self.epoch)
            || cap.kind != kind
        {
            return Err(IoError::AuthorityDenied);
        }
        Ok(())
    }
    fn acquire(&mut self, kind: AuthorityKind) -> Result<Capability, IoError> {
        self.begin_authority()?;
        let root = match kind {
            AuthorityKind::Read => &self.read_directory,
            AuthorityKind::Create => &self.create_directory,
        }
        .clone();
        let result = root
            .ok_or(IoError::AuthorityDenied)
            .and_then(|root| self.mint(kind, root));
        self.record_authority(
            match kind {
                AuthorityKind::Read => AuthorityOperation::AcquireRead,
                AuthorityKind::Create => AuthorityOperation::AcquireCreate,
            },
            None,
            "",
            &result,
        );
        result
    }
    pub fn read_authority(&mut self) -> Result<Capability, IoError> {
        self.acquire(AuthorityKind::Read)
    }
    pub fn create_authority(&mut self) -> Result<Capability, IoError> {
        self.acquire(AuthorityKind::Create)
    }
    fn narrow(
        &mut self,
        cap: &Capability,
        path: &str,
        kind: AuthorityKind,
    ) -> Result<Capability, IoError> {
        self.begin_authority()?;
        let result = (|| {
            self.validate_capability(cap, kind)?;
            let relative = relative(path)?;
            let target = cap.root.open_dir(relative)?;
            self.mint(kind, Arc::new(target))
        })();
        self.record_authority(
            match kind {
                AuthorityKind::Read => AuthorityOperation::NarrowRead,
                AuthorityKind::Create => AuthorityOperation::NarrowCreate,
            },
            self.scope_label(cap),
            path,
            &result,
        );
        result
    }
    pub fn narrow_read(&mut self, cap: &Capability, path: &str) -> Result<Capability, IoError> {
        self.narrow(cap, path, AuthorityKind::Read)
    }
    pub fn narrow_create(&mut self, cap: &Capability, path: &str) -> Result<Capability, IoError> {
        self.narrow(cap, path, AuthorityKind::Create)
    }
    /// Invalidate every issued copy. Host grants and all budgets remain in place;
    /// a trusted entry may acquire fresh authority in the new epoch.
    pub fn revoke_authorities(&mut self) {
        self.epoch = Arc::new(());
        self.report.authority.revocations = self.report.authority.revocations.saturating_add(1);
        if self.begin_authority().is_ok() {
            self.report.authority.events.push(AuthorityEvent {
                sequence: self.sequence,
                operation: AuthorityOperation::RevokeAll,
                scope: None,
                parent: None,
                path: String::new(),
                path_bytes: 0,
                path_truncated: false,
                outcome: IoOutcome::Ok,
            });
        }
    }
    pub fn read_text_at(&mut self, cap: &Capability, path: &str) -> Result<String, IoError> {
        self.begin()?;
        let before = self.report.bytes_read;
        let result = self
            .validate_capability(cap, AuthorityKind::Read)
            .and_then(|_| self.read_scoped(cap.root.as_ref(), path));
        self.record(
            IoOperation::ReadText,
            path,
            &result,
            self.report.bytes_read - before,
            false,
            self.scope_label(cap),
        );
        result
    }
    pub fn write_text_new_at(
        &mut self,
        cap: &Capability,
        path: &str,
        text: &str,
    ) -> Result<u64, IoWriteFailure> {
        self.begin().map_err(IoWriteFailure::from)?;
        let before = self.report.bytes_written;
        let mut created = false;
        let result = self
            .validate_capability(cap, AuthorityKind::Create)
            .and_then(|_| self.write_scoped(cap.root.as_ref(), path, text, &mut created));
        self.record(
            IoOperation::WriteTextNew,
            path,
            &result,
            self.report.bytes_written - before,
            created,
            self.scope_label(cap),
        );
        result.map_err(|error| IoWriteFailure {
            error,
            created,
            bytes: self.report.bytes_written - before,
        })
    }
    /// Reports remain owned by the host after interpreter success or failure.
    /// Reusing a host continues its budgets and appends to this same report.
    pub fn report(&self) -> &IoReport {
        &self.report
    }

    fn begin(&mut self) -> Result<(), IoError> {
        self.sequence = self.sequence.saturating_add(1);
        self.report.attempted_operations = self.report.attempted_operations.saturating_add(1);
        if self.report.events.len() >= self.limits.operations as usize {
            self.report.unrecorded_limit_rejections =
                self.report.unrecorded_limit_rejections.saturating_add(1);
            return Err(IoError::LimitReached);
        }
        Ok(())
    }
    fn record<T>(
        &mut self,
        operation: IoOperation,
        path: &str,
        result: &Result<T, IoError>,
        transferred_bytes: u64,
        created: bool,
        authority_scope: Option<u32>,
    ) {
        let mut end = path.len().min(PATH_LIMIT);
        while !path.is_char_boundary(end) {
            end -= 1;
        }
        self.report.events.push(IoEvent {
            resource: None,
            sequence: self.sequence,
            authority_scope,
            operation,
            path: path[..end].into(),
            path_truncated: end != path.len(),
            path_bytes: path.len() as u64,
            outcome: match result {
                Ok(_) => IoOutcome::Ok,
                Err(error) => IoOutcome::Error {
                    error: error.clone(),
                },
            },
            transferred_bytes,
            created,
        });
    }
    pub fn read_text(&mut self, path: &str) -> Result<String, IoError> {
        self.begin()?;
        let before = self.report.bytes_read;
        let directory = self.read_directory.clone();
        let result = if self.report.policy == IoPolicy::ExplicitAuthority {
            Err(IoError::AuthorityDenied)
        } else if let Some(root) = directory.filter(|root| root.is_memory()) {
            self.read_scoped(&root, path)
        } else {
            #[cfg(feature = "native-host")]
            {
                let root = self.read_root.clone();
                root.as_deref()
                    .ok_or(IoError::AuthorityDenied)
                    .and_then(|root| self.read_inner(root, path))
            }
            #[cfg(not(feature = "native-host"))]
            {
                Err(IoError::AuthorityDenied)
            }
        };
        self.record(
            IoOperation::ReadText,
            path,
            &result,
            self.report.bytes_read - before,
            false,
            None,
        );
        result
    }
    #[cfg(feature = "native-host")]
    fn read_inner(&mut self, root: &Path, path: &str) -> Result<String, IoError> {
        let relative = relative(path)?;
        let target = fs::canonicalize(root.join(relative)).map_err(IoError::from)?;
        if !target.starts_with(root) {
            return Err(IoError::AuthorityDenied);
        }
        if !target.metadata().map_err(IoError::from)?.is_file() {
            return Err(IoError::InvalidPath);
        }
        let remaining = self
            .limits
            .read_bytes
            .saturating_sub(self.report.bytes_read);
        if remaining == 0 {
            return Err(IoError::LimitReached);
        }
        let file = File::open(target).map_err(IoError::from)?;
        let metadata = file.metadata().map_err(IoError::from)?;
        if !metadata.is_file() {
            return Err(IoError::InvalidPath);
        }
        self.read_opened(file, metadata.len())
    }
    fn read_scoped(&mut self, root: &Directory, path: &str) -> Result<String, IoError> {
        let path = relative(path)?;
        // Reject a known special file before opening. The opened object is
        // checked again; the capability resolver owns containment throughout.
        if !root.metadata(path)?.is_file {
            return Err(IoError::InvalidPath);
        }
        if self
            .limits
            .read_bytes
            .saturating_sub(self.report.bytes_read)
            == 0
        {
            return Err(IoError::LimitReached);
        }
        let file = root.open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file {
            return Err(IoError::InvalidPath);
        }
        self.read_opened(file, metadata.len)
    }
    fn read_opened(&mut self, file: impl Read, length: u64) -> Result<String, IoError> {
        let remaining = self
            .limits
            .read_bytes
            .saturating_sub(self.report.bytes_read);
        if length > self.limits.file_bytes {
            return Err(IoError::TooLarge);
        }
        if length > remaining {
            return Err(IoError::LimitReached);
        }
        // One lookahead byte detects growth/oversize instead of returning a
        // silently truncated successful read. It is included in the report.
        let limit = (self.limits.file_bytes + 1).min(remaining + 1);
        let mut bytes = Vec::new();
        let result = file.take(limit).read_to_end(&mut bytes);
        self.report.bytes_read += bytes.len() as u64;
        result.map_err(IoError::from)?;
        if bytes.len() as u64 > self.limits.file_bytes {
            return Err(IoError::TooLarge);
        }
        if bytes.len() as u64 > remaining {
            return Err(IoError::LimitReached);
        }
        String::from_utf8(bytes).map_err(|_| IoError::InvalidUtf8)
    }
    pub fn write_text_new(&mut self, path: &str, text: &str) -> Result<u64, IoWriteFailure> {
        self.begin().map_err(IoWriteFailure::from)?;
        let before = self.report.bytes_written;
        let mut created = false;
        let directory = self.create_directory.clone();
        let result = if self.report.policy == IoPolicy::ExplicitAuthority {
            Err(IoError::AuthorityDenied)
        } else if let Some(root) = directory.filter(|root| root.is_memory()) {
            self.write_scoped(&root, path, text, &mut created)
        } else {
            #[cfg(feature = "native-host")]
            {
                let root = self.create_root.clone();
                root.as_deref()
                    .ok_or(IoError::AuthorityDenied)
                    .and_then(|root| self.write_inner(root, path, text, &mut created))
            }
            #[cfg(not(feature = "native-host"))]
            {
                Err(IoError::AuthorityDenied)
            }
        };
        self.record(
            IoOperation::WriteTextNew,
            path,
            &result,
            self.report.bytes_written - before,
            created,
            None,
        );
        result.map_err(|error| IoWriteFailure {
            error,
            created,
            bytes: self.report.bytes_written - before,
        })
    }
    fn write_scoped(
        &mut self,
        root: &Directory,
        path: &str,
        text: &str,
        created: &mut bool,
    ) -> Result<u64, IoError> {
        let path = relative(path)?;
        if text.len() as u64 > self.limits.file_bytes {
            return Err(IoError::TooLarge);
        }
        if text.len() as u64
            > self
                .limits
                .write_bytes
                .saturating_sub(self.report.bytes_written)
        {
            return Err(IoError::LimitReached);
        }
        let mut file = root.open_write_new(path)?;
        *created = true;
        let before = self.report.bytes_written;
        write_counted(&mut file, text.as_bytes(), &mut self.report.bytes_written)
            .map_err(IoError::from)?;
        file.sync().map_err(IoError::from)?;
        Ok(self.report.bytes_written - before)
    }
    #[cfg(feature = "native-host")]
    fn write_inner(
        &mut self,
        root: &Path,
        path: &str,
        text: &str,
        created: &mut bool,
    ) -> Result<u64, IoError> {
        let relative = Path::new(relative(path)?);
        if text.len() as u64 > self.limits.file_bytes {
            return Err(IoError::TooLarge);
        }
        if text.len() as u64
            > self
                .limits
                .write_bytes
                .saturating_sub(self.report.bytes_written)
        {
            return Err(IoError::LimitReached);
        }
        let parent = fs::canonicalize(root.join(relative.parent().expect("relative file parent")))
            .map_err(IoError::from)?;
        if !parent.starts_with(root) {
            return Err(IoError::AuthorityDenied);
        }
        if !parent.is_dir() {
            return Err(IoError::InvalidPath);
        }
        let target = parent.join(relative.file_name().expect("relative file name"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(IoError::from)?;
        *created = true;
        let before = self.report.bytes_written;
        write_counted(&mut file, text.as_bytes(), &mut self.report.bytes_written)
            .map_err(IoError::from)?;
        file.sync_all().map_err(IoError::from)?;
        Ok(self.report.bytes_written - before)
    }
}

fn relative(path: &str) -> Result<&str, IoError> {
    if path.is_empty() || path.len() > PATH_LIMIT || path.split('/').count() > 128 {
        return Err(IoError::InvalidPath);
    }
    for part in path.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.len() > 255
            || part.ends_with(['.', ' '])
            || part
                .chars()
                .any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
        {
            return Err(IoError::InvalidPath);
        }
        let base = part
            .split('.')
            .next()
            .expect("component")
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"]
            .contains(&base.as_str())
            || ["COM", "LPT"].iter().any(|prefix| {
                base.strip_prefix(prefix).is_some_and(|rest| {
                    ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"].contains(&rest)
                })
            });
        if reserved {
            return Err(IoError::InvalidPath);
        }
    }
    Ok(path)
}

fn write_counted(writer: &mut impl Write, bytes: &[u8], count: &mut u64) -> io::Result<()> {
    let mut remaining = bytes;
    while !remaining.is_empty() {
        match writer.write(remaining) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "file write made no progress",
                ));
            }
            Ok(n) => {
                *count += n as u64;
                remaining = &remaining[n..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct FailingWriter {
        calls: usize,
        accepted: Vec<u8>,
    }
    impl Write for FailingWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            match self.calls {
                1 => Err(io::ErrorKind::Interrupted.into()),
                2 => {
                    self.accepted.extend_from_slice(&bytes[..2]);
                    Ok(2)
                }
                _ => Err(io::ErrorKind::Other.into()),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    #[test]
    fn partial_write_accounting_keeps_acknowledged_bytes_after_failure() {
        let mut writer = FailingWriter {
            calls: 0,
            accepted: Vec::new(),
        };
        let mut count = 7;
        assert!(write_counted(&mut writer, b"abcd", &mut count).is_err());
        assert_eq!(count, 9);
        assert_eq!(writer.accepted, b"ab");
        let mut sink: &mut [u8] = &mut [];
        assert_eq!(
            write_counted(&mut sink, b"x", &mut count)
                .unwrap_err()
                .kind(),
            io::ErrorKind::WriteZero
        );
        assert_eq!(count, 9);
    }
    #[test]
    fn fresh_virtual_grants_keep_the_volume_and_boundary_with_new_issuer_and_budgets() {
        let volume = MemoryVolume::new();
        volume.seed_file("input", b"first").unwrap();
        let mut original = IoHost::with_memory(
            Some(volume.root()),
            None,
            IoLimits::default(),
            IoPolicy::ExplicitAuthority,
        )
        .unwrap();
        let old = original.read_authority().unwrap();
        original.read_text_at(&old, "input").unwrap();
        let mut fresh = original.fresh_grants();
        assert_eq!(
            fresh.report().scoped_boundary,
            ScopedIoBoundary::VirtualDirectories
        );
        assert_eq!(fresh.report().policy, IoPolicy::ExplicitAuthority);
        assert_eq!(fresh.report().attempted_operations, 0);
        assert_eq!(fresh.report().authority.attempted_operations, 0);
        assert_eq!(
            fresh.read_text_at(&old, "input"),
            Err(IoError::AuthorityDenied)
        );
        let new = fresh.read_authority().unwrap();
        assert_ne!(old, new);
        volume.append_file("input", b"!").unwrap();
        assert_eq!(fresh.read_text_at(&new, "input").unwrap(), "first!");
        assert_eq!(original.report().bytes_read, 5);
    }
}
