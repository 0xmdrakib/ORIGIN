//! Sealed directory/file adapters. Authority, quotas and resource ownership
//! remain in IoHost; storage never mints a source capability.
use super::{IoError, memory::MemoryDirectory, resources::WriteSink};
use std::{
    fmt::Debug,
    io::{self, Read},
};

#[derive(Debug, Clone, Copy)]
pub(super) struct Metadata {
    pub(super) is_file: bool,
    pub(super) len: u64,
}

pub(super) trait ReadSource: Read + Debug + Send {
    fn metadata(&self) -> Result<Metadata, IoError>;
}

#[cfg(feature = "native-host")]
impl ReadSource for cap_std::fs::File {
    fn metadata(&self) -> Result<Metadata, IoError> {
        let value = cap_std::fs::File::metadata(self).map_err(IoError::from)?;
        Ok(Metadata {
            is_file: value.is_file(),
            len: value.len(),
        })
    }
}

#[derive(Debug)]
pub(super) enum Directory {
    #[cfg(feature = "native-host")]
    Native(cap_std::fs::Dir),
    Memory(MemoryDirectory),
}

impl Directory {
    pub(super) fn is_memory(&self) -> bool {
        matches!(self, Self::Memory(_))
    }
    pub(super) fn open_dir(&self, path: &str) -> Result<Self, IoError> {
        match self {
            #[cfg(feature = "native-host")]
            Self::Native(root) => root.open_dir(path).map(Self::Native).map_err(IoError::from),
            Self::Memory(root) => root.open_dir(path).map(Self::Memory),
        }
    }
    pub(super) fn metadata(&self, path: &str) -> Result<Metadata, IoError> {
        match self {
            #[cfg(feature = "native-host")]
            Self::Native(root) => {
                let value = root.metadata(path).map_err(IoError::from)?;
                Ok(Metadata {
                    is_file: value.is_file(),
                    len: value.len(),
                })
            }
            Self::Memory(root) => root.metadata(path),
        }
    }
    pub(super) fn open(&self, path: &str) -> Result<Box<dyn ReadSource>, IoError> {
        match self {
            #[cfg(feature = "native-host")]
            Self::Native(root) => root
                .open(path)
                .map(|file| Box::new(file) as Box<dyn ReadSource>)
                .map_err(IoError::from),
            Self::Memory(root) => root
                .open(path)
                .map(|file| Box::new(file) as Box<dyn ReadSource>),
        }
    }
    pub(super) fn open_write_new(&self, path: &str) -> Result<Box<dyn WriteSink>, IoError> {
        match self {
            #[cfg(feature = "native-host")]
            Self::Native(root) => {
                let mut options = cap_std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                root.open_with(path, &options)
                    .map(|file| Box::new(file) as Box<dyn WriteSink>)
                    .map_err(IoError::from)
            }
            Self::Memory(root) => root
                .create_file(path)
                .map(|file| Box::new(file) as Box<dyn WriteSink>),
        }
    }
}

// The private memory adapter can report a typed quota failure through std IO
// traits without inventing an operating-system errno. Native IO conversion is
// unchanged unless an adapter explicitly created this sealed error.
#[derive(Debug)]
struct StorageError(IoError);
impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "virtual storage failure: {:?}", self.0)
    }
}
impl std::error::Error for StorageError {}
pub(super) fn io_error(error: IoError) -> io::Error {
    io::Error::other(StorageError(error))
}
pub(super) fn classify(error: &io::Error) -> Option<IoError> {
    error
        .get_ref()?
        .downcast_ref::<StorageError>()
        .map(|error| error.0.clone())
}
