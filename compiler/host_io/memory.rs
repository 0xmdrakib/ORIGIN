//! Bounded host-owned virtual storage. Files contain raw bytes; UTF-8 decoding
//! and language IO quotas belong to the shared host policy, not this volume.
use super::{
    IoError, relative,
    resources::WriteSink,
    storage::{self, Metadata, ReadSource},
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    sync::{Arc, Mutex},
};

const ENTRY_LIMIT: u32 = 1024;
const VOLUME_BYTE_LIMIT: u64 = 8 * 1_048_576;

/// Additional finite storage bounds, independent of per-host IO transfer limits.
/// The implicit root is excluded from entries; raw bytes across all files count.
#[derive(Debug, Clone, Copy)]
pub struct MemoryLimits {
    pub entries: u32,
    pub bytes: u64,
}
impl Default for MemoryLimits {
    fn default() -> Self {
        Self {
            entries: ENTRY_LIMIT,
            bytes: VOLUME_BYTE_LIMIT,
        }
    }
}

/// Trusted host view. Paths are sorted and relative to the implicit root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemorySnapshot {
    pub directories: Vec<String>,
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug)]
enum Node {
    Directory(BTreeMap<String, u32>),
    File(Vec<u8>),
}
#[derive(Debug)]
struct Store {
    nodes: Vec<Node>,
    paths: Vec<String>,
    limits: MemoryLimits,
    bytes: u64,
}
impl Store {
    fn lookup(&self, start: u32, path: &str) -> Result<u32, IoError> {
        let mut id = start;
        for component in path.split('/') {
            let Node::Directory(entries) = &self.nodes[id as usize] else {
                return Err(IoError::InvalidPath);
            };
            id = *entries.get(component).ok_or(IoError::NotFound)?;
        }
        Ok(id)
    }
    fn parent<'a>(&self, start: u32, path: &'a str) -> Result<(u32, &'a str), IoError> {
        let (parent, name) = match path.rsplit_once('/') {
            Some((parent, name)) => (self.lookup(start, parent)?, name),
            None => (start, path),
        };
        if !matches!(self.nodes[parent as usize], Node::Directory(_)) {
            return Err(IoError::InvalidPath);
        }
        Ok((parent, name))
    }
    fn insert(&mut self, start: u32, path: &str, node: Node) -> Result<u32, IoError> {
        let (parent, name) = self.parent(start, path)?;
        let Node::Directory(entries) = &self.nodes[parent as usize] else {
            unreachable!()
        };
        if entries.contains_key(name) {
            return Err(IoError::AlreadyExists);
        }
        if self.nodes.len() > self.limits.entries as usize {
            return Err(IoError::LimitReached);
        }
        let parent_path = &self.paths[parent as usize];
        let full_path = if parent_path.is_empty() {
            name.to_owned()
        } else {
            format!("{parent_path}/{name}")
        };
        // Narrowing does not evade the volume's portable path/depth bounds.
        relative(&full_path)?;
        let bytes = match &node {
            Node::File(bytes) => bytes.len() as u64,
            Node::Directory(_) => 0,
        };
        if bytes > self.limits.bytes.saturating_sub(self.bytes) {
            return Err(IoError::LimitReached);
        }
        let id = self.nodes.len() as u32;
        self.nodes.push(node);
        self.paths.push(full_path);
        let Node::Directory(entries) = &mut self.nodes[parent as usize] else {
            unreachable!()
        };
        entries.insert(name.into(), id);
        self.bytes += bytes;
        Ok(id)
    }
}

/// Clone retains the same volume, including all acknowledged mutations.
#[derive(Debug, Clone)]
pub struct MemoryVolume {
    store: Arc<Mutex<Store>>,
}
impl Default for MemoryVolume {
    fn default() -> Self {
        Self::new()
    }
}
impl MemoryVolume {
    pub fn new() -> Self {
        Self::with_limits(MemoryLimits::default()).expect("default virtual storage limits")
    }
    pub fn with_limits(limits: MemoryLimits) -> Result<Self, IoError> {
        if limits.entries > ENTRY_LIMIT || limits.bytes > VOLUME_BYTE_LIMIT {
            return Err(IoError::LimitReached);
        }
        Ok(Self {
            store: Arc::new(Mutex::new(Store {
                nodes: vec![Node::Directory(BTreeMap::new())],
                paths: vec![String::new()],
                limits,
                bytes: 0,
            })),
        })
    }
    pub fn root(&self) -> MemoryDirectory {
        MemoryDirectory {
            store: self.store.clone(),
            id: 0,
        }
    }
    pub fn directory(&self, path: &str) -> Result<MemoryDirectory, IoError> {
        relative(path)?;
        self.root().open_dir(path)
    }
    /// Seed exactly one directory. Parents must exist; no aliases are supported.
    pub fn seed_directory(&self, path: &str) -> Result<(), IoError> {
        relative(path)?;
        self.store.lock().expect("virtual storage lock").insert(
            0,
            path,
            Node::Directory(BTreeMap::new()),
        )?;
        Ok(())
    }
    /// Atomic exclusive host initialization. Invalid UTF-8 file bytes are valid.
    pub fn seed_file(&self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        relative(path)?;
        let mut store = self.store.lock().expect("virtual storage lock");
        // Admission precedes copying a potentially large trusted input buffer.
        let (parent, name) = store.parent(0, path)?;
        let Node::Directory(entries) = &store.nodes[parent as usize] else {
            unreachable!()
        };
        if entries.contains_key(name) {
            return Err(IoError::AlreadyExists);
        }
        if store.nodes.len() > store.limits.entries as usize
            || bytes.len() as u64 > store.limits.bytes.saturating_sub(store.bytes)
        {
            return Err(IoError::LimitReached);
        }
        store.insert(0, path, Node::File(bytes.to_vec()))?;
        Ok(())
    }
    /// Trusted host growth, atomic all-or-error and subject to volume bounds.
    pub fn append_file(&self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        relative(path)?;
        let mut store = self.store.lock().expect("virtual storage lock");
        let id = store.lookup(0, path)?;
        if !matches!(store.nodes[id as usize], Node::File(_)) {
            return Err(IoError::InvalidPath);
        }
        if bytes.len() as u64 > store.limits.bytes.saturating_sub(store.bytes) {
            return Err(IoError::LimitReached);
        }
        let Node::File(file) = &mut store.nodes[id as usize] else {
            unreachable!()
        };
        file.extend_from_slice(bytes);
        store.bytes += bytes.len() as u64;
        Ok(())
    }
    pub fn snapshot(&self) -> MemorySnapshot {
        let store = self.store.lock().expect("virtual storage lock");
        let mut result = MemorySnapshot {
            directories: Vec::new(),
            files: BTreeMap::new(),
        };
        for (node, path) in store.nodes.iter().zip(&store.paths).skip(1) {
            match node {
                Node::Directory(_) => result.directories.push(path.clone()),
                Node::File(bytes) => {
                    result.files.insert(path.clone(), bytes.clone());
                }
            }
        }
        result.directories.sort();
        result
    }
}

/// Stable directory object; construction is restricted to trusted volume APIs.
#[derive(Debug, Clone)]
pub struct MemoryDirectory {
    store: Arc<Mutex<Store>>,
    id: u32,
}
impl MemoryDirectory {
    pub(super) fn open_dir(&self, path: &str) -> Result<Self, IoError> {
        let store = self.store.lock().expect("virtual storage lock");
        let id = store.lookup(self.id, path)?;
        if !matches!(store.nodes[id as usize], Node::Directory(_)) {
            return Err(IoError::InvalidPath);
        }
        Ok(Self {
            store: self.store.clone(),
            id,
        })
    }
    pub(super) fn metadata(&self, path: &str) -> Result<Metadata, IoError> {
        let store = self.store.lock().expect("virtual storage lock");
        Ok(match &store.nodes[store.lookup(self.id, path)? as usize] {
            Node::Directory(_) => Metadata {
                is_file: false,
                len: 0,
            },
            Node::File(bytes) => Metadata {
                is_file: true,
                len: bytes.len() as u64,
            },
        })
    }
    pub(super) fn open(&self, path: &str) -> Result<MemoryReader, IoError> {
        let store = self.store.lock().expect("virtual storage lock");
        let id = store.lookup(self.id, path)?;
        if !matches!(store.nodes[id as usize], Node::File(_)) {
            return Err(IoError::InvalidPath);
        }
        Ok(MemoryReader {
            store: self.store.clone(),
            id,
            cursor: 0,
        })
    }
    pub(super) fn create_file(&self, path: &str) -> Result<MemoryWriter, IoError> {
        let id = self.store.lock().expect("virtual storage lock").insert(
            self.id,
            path,
            Node::File(Vec::new()),
        )?;
        Ok(MemoryWriter {
            store: self.store.clone(),
            id,
            cursor: 0,
        })
    }
}

#[derive(Debug)]
pub(super) struct MemoryReader {
    store: Arc<Mutex<Store>>,
    id: u32,
    cursor: usize,
}
impl Read for MemoryReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let store = self.store.lock().expect("virtual storage lock");
        let Node::File(bytes) = &store.nodes[self.id as usize] else {
            unreachable!()
        };
        let count = buffer.len().min(bytes.len().saturating_sub(self.cursor));
        buffer[..count].copy_from_slice(&bytes[self.cursor..self.cursor + count]);
        self.cursor += count;
        Ok(count)
    }
}
impl ReadSource for MemoryReader {
    fn metadata(&self) -> Result<Metadata, IoError> {
        let store = self.store.lock().expect("virtual storage lock");
        let Node::File(bytes) = &store.nodes[self.id as usize] else {
            unreachable!()
        };
        Ok(Metadata {
            is_file: true,
            len: bytes.len() as u64,
        })
    }
}

#[derive(Debug)]
pub(super) struct MemoryWriter {
    store: Arc<Mutex<Store>>,
    id: u32,
    cursor: usize,
}
impl Write for MemoryWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut store = self.store.lock().expect("virtual storage lock");
        let Node::File(file) = &store.nodes[self.id as usize] else {
            unreachable!()
        };
        let length = file.len();
        // Like a non-append native file, retain this writer's position even
        // when the trusted host appends bytes through another handle. Existing
        // tail bytes can be overwritten without consuming volume capacity.
        let overwrite = length.saturating_sub(self.cursor);
        let remaining = store.limits.bytes.saturating_sub(store.bytes) as usize;
        let count = overwrite.saturating_add(remaining).min(bytes.len());
        if count == 0 && !bytes.is_empty() {
            return Err(storage::io_error(IoError::LimitReached));
        }
        let end = self.cursor + count;
        let growth = end.saturating_sub(length);
        let Node::File(file) = &mut store.nodes[self.id as usize] else {
            unreachable!()
        };
        if growth != 0 {
            file.resize(end, 0);
        }
        file[self.cursor..end].copy_from_slice(&bytes[..count]);
        self.cursor = end;
        store.bytes += growth as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl WriteSink for MemoryWriter {
    // Completion is in-memory visibility only, never filesystem persistence.
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}
