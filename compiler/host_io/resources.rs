//! Owned native read/write resources and sealed temporary borrow tokens. Closing never
//! consumes interpreter fuel or an IO-attempt budget.
use super::*;
use std::collections::BTreeMap;

pub(super) const RESOURCE_LIMIT: u32 = 32;
#[derive(Clone)]
pub struct ReadHandle {
    issuer: Arc<()>,
    epoch: Arc<()>,
    id: u32,
    scope: u32,
}
impl std::fmt::Debug for ReadHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadHandle")
            .field("resource", &self.id)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}
impl PartialEq for ReadHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.issuer, &other.issuer)
            && Arc::ptr_eq(&self.epoch, &other.epoch)
            && self.id == other.id
    }
}
impl Eq for ReadHandle {}
#[derive(Clone)]
pub struct WriteHandle {
    issuer: Arc<()>,
    epoch: Arc<()>,
    id: u32,
    scope: u32,
}
impl std::fmt::Debug for WriteHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WriteHandle")
            .field("resource", &self.id)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}
impl PartialEq for WriteHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.issuer, &other.issuer)
            && Arc::ptr_eq(&self.epoch, &other.epoch)
            && self.id == other.id
    }
}
impl Eq for WriteHandle {}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    ScopeExit,
    Return,
    Break,
    Continue,
    Propagate,
    Trap,
    Explicit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceOperation {
    OpenRead,
    CloseRead,
    OpenWrite,
    CloseWrite,
}
#[derive(Debug, Clone, Serialize)]
pub struct ResourceEvent {
    pub sequence: u64,
    pub operation: ResourceOperation,
    pub resource: u32,
    pub authority_scope: u32,
    pub reason: Option<CloseReason>,
    pub finalization: Option<WriteFinalization>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResourceReport {
    pub live_handles: u32,
    pub peak_handles: u32,
    pub opened_handles: u32,
    pub closed_handles: u32,
    pub finished_writers: u32,
    pub failed_writers: u32,
    pub aborted_writers: u32,
    pub events: Vec<ResourceEvent>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct TextLine {
    pub text: String,
    pub end: bool,
}
#[derive(Debug)]
struct Reader {
    file: Box<dyn storage::ReadSource>,
    path: String,
    scope: u32,
    buffer: Vec<u8>,
    cursor: usize,
    scan: usize,
    eof: bool,
    bytes: u64,
    failed: Option<IoError>,
}
impl Reader {
    fn next(&mut self, limits: IoLimits, total: &mut u64) -> Result<TextLine, IoError> {
        if let Some(error) = &self.failed {
            return Err(error.clone());
        }
        let result = (|| {
            loop {
                let newline = self.buffer[self.scan..]
                    .iter()
                    .position(|b| *b == b'\n')
                    .map(|i| self.scan + i + 1);
                self.scan = self.buffer.len();
                if let Some(end) = newline {
                    let text = String::from_utf8(self.buffer[self.cursor..end].to_vec())
                        .map_err(|_| IoError::InvalidUtf8)?;
                    self.cursor = end;
                    self.scan = end;
                    return Ok(TextLine { text, end: false });
                }
                if self.eof {
                    let text = String::from_utf8(self.buffer[self.cursor..].to_vec())
                        .map_err(|_| IoError::InvalidUtf8)?;
                    self.cursor = self.buffer.len();
                    return Ok(TextLine {
                        end: text.is_empty(),
                        text,
                    });
                }
                if *total > limits.read_bytes {
                    return Err(IoError::LimitReached);
                }
                if self.bytes > limits.file_bytes {
                    return Err(IoError::TooLarge);
                }
                if self.cursor > 0 {
                    self.buffer.drain(..self.cursor);
                    self.scan -= self.cursor;
                    self.cursor = 0;
                }
                // Prefetch only within remaining limits. A single lookahead
                // byte at an exhausted limit distinguishes EOF from excess.
                let count = 8192u64
                    .min(limits.read_bytes.saturating_sub(*total).max(1))
                    .min(limits.file_bytes.saturating_sub(self.bytes).max(1))
                    as usize;
                let mut bytes = [0u8; 8192];
                let count = match self.file.read(&mut bytes[..count]) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    value => value.map_err(IoError::from)?,
                };
                *total += count as u64;
                self.bytes += count as u64;
                if self.bytes > limits.file_bytes {
                    return Err(IoError::TooLarge);
                }
                if *total > limits.read_bytes {
                    return Err(IoError::LimitReached);
                }
                self.buffer.extend_from_slice(&bytes[..count]);
                self.eof = count == 0;
            }
        })();
        if let Err(error) = &result {
            self.failed = Some(error.clone());
        }
        result
    }
}
#[derive(Debug, Default)]
pub(super) struct ResourceTable {
    next: u32,
    slots: BTreeMap<u32, Reader>,
    writers: BTreeMap<u32, Writer>,
    #[cfg(test)]
    fault: Option<FaultPlan>,
}
impl IoHost {
    pub fn open_read(&mut self, cap: &Capability, path: &str) -> Result<ReadHandle, IoError> {
        self.begin()?;
        let result = (|| {
            self.validate_capability(cap, AuthorityKind::Read)?;
            let relative = relative(path)?;
            if self.report.resources.live_handles >= self.limits.resources {
                return Err(IoError::LimitReached);
            }
            if !cap.root.metadata(relative)?.is_file {
                return Err(IoError::InvalidPath);
            }
            let file = cap.root.open(relative)?;
            let metadata = file.metadata()?;
            if !metadata.is_file {
                return Err(IoError::InvalidPath);
            }
            if metadata.len > self.limits.file_bytes {
                return Err(IoError::TooLarge);
            }
            self.resources.next = self
                .resources
                .next
                .checked_add(1)
                .ok_or(IoError::LimitReached)?;
            let id = self.resources.next;
            self.resources.slots.insert(
                id,
                Reader {
                    file,
                    path: path.into(),
                    scope: cap.scope,
                    buffer: Vec::new(),
                    cursor: 0,
                    scan: 0,
                    eof: false,
                    bytes: 0,
                    failed: None,
                },
            );
            self.report.resources.live_handles += 1;
            self.report.resources.opened_handles += 1;
            self.report.resources.peak_handles = self
                .report
                .resources
                .peak_handles
                .max(self.report.resources.live_handles);
            Ok(ReadHandle {
                issuer: self.issuer.clone(),
                epoch: self.epoch.clone(),
                id,
                scope: cap.scope,
            })
        })();
        self.record(
            IoOperation::OpenRead,
            path,
            &result,
            0,
            false,
            self.scope_label(cap),
        );
        if let Ok(handle) = &result {
            self.report
                .events
                .last_mut()
                .expect("recorded open")
                .resource = Some(handle.id);
            self.resource_event(ResourceOperation::OpenRead, handle.id, handle.scope, None);
        }
        result
    }
    pub fn read_line(&mut self, handle: &ReadHandle) -> Result<TextLine, IoError> {
        self.begin()?;
        let before = self.report.bytes_read;
        let valid = Arc::ptr_eq(&self.issuer, &handle.issuer);
        let result = if !valid || !Arc::ptr_eq(&self.epoch, &handle.epoch) {
            Err(IoError::AuthorityDenied)
        } else if let Some(reader) = self.resources.slots.get_mut(&handle.id) {
            reader.next(self.limits, &mut self.report.bytes_read)
        } else {
            Err(IoError::AuthorityDenied)
        };
        let path = self
            .resources
            .slots
            .get(&handle.id)
            .filter(|_| valid)
            .map(|r| r.path.clone())
            .unwrap_or_default();
        self.record(
            IoOperation::ReadLine,
            &path,
            &result,
            self.report.bytes_read - before,
            false,
            valid.then_some(handle.scope),
        );
        self.report
            .events
            .last_mut()
            .expect("recorded read")
            .resource = valid.then_some(handle.id);
        result
    }
    /// Close an owned slot even after revocation, fuel or audit-attempt limits.
    /// False means the token belongs elsewhere or was already closed.
    pub fn close_read(&mut self, handle: &ReadHandle, reason: CloseReason) -> bool {
        if !Arc::ptr_eq(&self.issuer, &handle.issuer) {
            return false;
        }
        self.close_reader_id(handle.id, reason)
    }
    fn close_reader_id(&mut self, id: u32, reason: CloseReason) -> bool {
        let Some(reader) = self.resources.slots.remove(&id) else {
            return false;
        };
        let scope = reader.scope;
        drop(reader);
        self.report.resources.live_handles -= 1;
        self.report.resources.closed_handles += 1;
        self.resource_event(ResourceOperation::CloseRead, id, scope, Some(reason));
        true
    }
    fn resource_event(
        &mut self,
        operation: ResourceOperation,
        resource: u32,
        scope: u32,
        reason: Option<CloseReason>,
    ) {
        self.sequence = self.sequence.saturating_add(1);
        // Each successful open consumes one of at most 256 IO attempts and can
        // close once, so at most 512 events are retained without a close veto.
        self.report.resources.events.push(ResourceEvent {
            sequence: self.sequence,
            operation,
            resource,
            authority_scope: scope,
            reason,
            finalization: None,
        });
    }
    pub(crate) fn resource_checkpoint(&self) -> u32 {
        self.resources.next
    }
    pub(crate) fn close_resources_after(&mut self, checkpoint: u32, reason: CloseReason) {
        let range = (
            std::ops::Bound::Excluded(checkpoint),
            std::ops::Bound::Unbounded,
        );
        let mut ids: Vec<_> = self
            .resources
            .slots
            .range(range)
            .map(|(id, _)| *id)
            .chain(self.resources.writers.range(range).map(|(id, _)| *id))
            .collect();
        ids.sort_unstable();
        for id in ids.into_iter().rev() {
            if !self.close_reader_id(id, reason) {
                self.close_writer_id(id, reason, false);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteStatus {
    Finished,
    Failed,
    Aborted,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WriteFinalization {
    pub status: WriteStatus,
    pub created: bool,
    pub bytes: u64,
    pub error: Option<IoError>,
}
#[derive(Debug, Clone)]
pub struct WriteClose {
    pub missing_finish: bool,
    pub finalization: WriteFinalization,
}
pub(super) trait WriteSink: Write + std::fmt::Debug + Send {
    fn sync(&mut self) -> io::Result<()>;
}
#[cfg(feature = "native-host")]
impl WriteSink for cap_std::fs::File {
    fn sync(&mut self) -> io::Result<()> {
        self.sync_all()
    }
}
#[derive(Debug)]
struct Writer {
    file: Option<Box<dyn WriteSink>>,
    path: String,
    scope: u32,
    bytes: u64,
    failed: Option<IoError>,
    finalized: Option<WriteFinalization>,
}
impl Writer {
    fn failure(&self, error: IoError) -> IoWriteFailure {
        IoWriteFailure {
            error,
            created: true,
            bytes: self.bytes,
        }
    }
    fn write(
        &mut self,
        text: &str,
        limits: IoLimits,
        total: &mut u64,
    ) -> Result<u64, IoWriteFailure> {
        if self.file.is_none() {
            return Err(self.failure(IoError::AuthorityDenied));
        }
        if let Some(e) = &self.failed {
            return Err(self.failure(e.clone()));
        }
        if text.len() as u64 > limits.file_bytes.saturating_sub(self.bytes) {
            return Err(self.failure(IoError::TooLarge));
        }
        if text.len() as u64 > limits.write_bytes.saturating_sub(*total) {
            return Err(self.failure(IoError::LimitReached));
        }
        let before = *total;
        let result = write_counted(
            self.file.as_mut().expect("open writer"),
            text.as_bytes(),
            total,
        );
        self.bytes += *total - before;
        if let Err(e) = result {
            let e = IoError::from(e);
            self.failed = Some(e.clone());
            return Err(self.failure(e));
        }
        Ok(*total - before)
    }
    fn finish(&mut self) -> Result<u64, IoWriteFailure> {
        let Some(mut file) = self.file.take() else {
            return Err(self.failure(IoError::AuthorityDenied));
        };
        let error = if let Some(e) = &self.failed {
            Some(e.clone())
        } else {
            file.sync().err().map(IoError::from)
        };
        drop(file);
        let finalization = WriteFinalization {
            status: if error.is_some() {
                WriteStatus::Failed
            } else {
                WriteStatus::Finished
            },
            created: true,
            bytes: self.bytes,
            error: error.clone(),
        };
        self.finalized = Some(finalization);
        if let Some(e) = error {
            Err(self.failure(e))
        } else {
            Ok(self.bytes)
        }
    }
}
impl IoHost {
    pub fn open_write_new(
        &mut self,
        cap: &Capability,
        path: &str,
    ) -> Result<WriteHandle, IoWriteFailure> {
        self.begin().map_err(IoWriteFailure::from)?;
        let result = (|| {
            self.validate_capability(cap, AuthorityKind::Create)?;
            let path_value = relative(path)?;
            if self.report.resources.live_handles >= self.limits.resources {
                return Err(IoError::LimitReached);
            }
            let file = cap.root.open_write_new(path_value)?;
            self.resources.next = self
                .resources
                .next
                .checked_add(1)
                .ok_or(IoError::LimitReached)?;
            let id = self.resources.next;
            #[cfg(test)]
            let file: Box<dyn WriteSink> = match self.resources.fault.take() {
                Some(fault) => Box::new(FaultFile {
                    file,
                    fault,
                    written: 0,
                    interrupted: false,
                }),
                None => file,
            };
            self.resources.writers.insert(
                id,
                Writer {
                    file: Some(file),
                    path: path.into(),
                    scope: cap.scope,
                    bytes: 0,
                    failed: None,
                    finalized: None,
                },
            );
            self.report.resources.live_handles += 1;
            self.report.resources.opened_handles += 1;
            self.report.resources.peak_handles = self
                .report
                .resources
                .peak_handles
                .max(self.report.resources.live_handles);
            Ok(WriteHandle {
                issuer: self.issuer.clone(),
                epoch: self.epoch.clone(),
                id,
                scope: cap.scope,
            })
        })();
        self.record(
            IoOperation::OpenWrite,
            path,
            &result,
            0,
            result.is_ok(),
            self.scope_label(cap),
        );
        if let Ok(h) = &result {
            self.report.events.last_mut().expect("open event").resource = Some(h.id);
            self.resource_event(ResourceOperation::OpenWrite, h.id, h.scope, None);
        }
        result.map_err(IoWriteFailure::from)
    }
    pub fn write_text(&mut self, handle: &WriteHandle, text: &str) -> Result<u64, IoWriteFailure> {
        self.writer_operation(handle, Some(text))
    }
    pub fn finish_write(&mut self, handle: &WriteHandle) -> Result<u64, IoWriteFailure> {
        self.writer_operation(handle, None)
    }
    fn writer_operation(
        &mut self,
        handle: &WriteHandle,
        text: Option<&str>,
    ) -> Result<u64, IoWriteFailure> {
        if let Err(error) = self.begin() {
            return Err(self.writer_failure(handle, error));
        }
        let before = self.report.bytes_written;
        let known = Arc::ptr_eq(&self.issuer, &handle.issuer);
        let result = if !known || !Arc::ptr_eq(&self.epoch, &handle.epoch) {
            Err(self.writer_failure(handle, IoError::AuthorityDenied))
        } else if let Some(writer) = self.resources.writers.get_mut(&handle.id) {
            if let Some(text) = text {
                writer.write(text, self.limits, &mut self.report.bytes_written)
            } else {
                writer.finish()
            }
        } else {
            Err(IoError::AuthorityDenied.into())
        };
        let path = self
            .resources
            .writers
            .get(&handle.id)
            .filter(|_| known)
            .map(|w| w.path.clone())
            .unwrap_or_default();
        let outcome = result.as_ref().map(|_| ()).map_err(|e| e.error.clone());
        self.record(
            if text.is_some() {
                IoOperation::WriteText
            } else {
                IoOperation::FinishWrite
            },
            &path,
            &outcome,
            self.report.bytes_written - before,
            false,
            known.then_some(handle.scope),
        );
        self.report
            .events
            .last_mut()
            .expect("writer event")
            .resource = known.then_some(handle.id);
        result
    }
    fn writer_failure(&self, handle: &WriteHandle, error: IoError) -> IoWriteFailure {
        if Arc::ptr_eq(&self.issuer, &handle.issuer)
            && let Some(writer) = self.resources.writers.get(&handle.id)
        {
            writer.failure(error)
        } else {
            error.into()
        }
    }
    /// Release the owner even after revocation or exhausted operation budgets.
    pub fn close_write(
        &mut self,
        handle: &WriteHandle,
        reason: CloseReason,
        require_finish: bool,
    ) -> Option<WriteClose> {
        if !Arc::ptr_eq(&self.issuer, &handle.issuer) {
            return None;
        }
        self.close_writer_id(handle.id, reason, require_finish)
    }
    fn close_writer_id(
        &mut self,
        id: u32,
        reason: CloseReason,
        require_finish: bool,
    ) -> Option<WriteClose> {
        let writer = self.resources.writers.remove(&id)?;
        let scope = writer.scope;
        let missing_finish = require_finish && writer.finalized.is_none();
        let finalization = writer.finalized.clone().unwrap_or(WriteFinalization {
            status: WriteStatus::Aborted,
            created: true,
            bytes: writer.bytes,
            error: writer.failed.clone(),
        });
        drop(writer);
        self.report.resources.live_handles -= 1;
        self.report.resources.closed_handles += 1;
        match finalization.status {
            WriteStatus::Finished => self.report.resources.finished_writers += 1,
            WriteStatus::Failed => self.report.resources.failed_writers += 1,
            WriteStatus::Aborted => self.report.resources.aborted_writers += 1,
        }
        self.resource_event(
            ResourceOperation::CloseWrite,
            id,
            scope,
            Some(if missing_finish {
                CloseReason::Trap
            } else {
                reason
            }),
        );
        self.report
            .resources
            .events
            .last_mut()
            .expect("close event")
            .finalization = Some(finalization.clone());
        Some(WriteClose {
            missing_finish,
            finalization,
        })
    }
}
#[cfg(test)]
#[derive(Debug, Clone, Default)]
struct FaultPlan {
    max_chunk: usize,
    sync_calls: Arc<std::sync::atomic::AtomicUsize>,
    write_after: Option<usize>,
    sync_error: bool,
    write_zero: bool,
    interrupt_once: bool,
}
#[cfg(test)]
#[derive(Debug)]
struct FaultFile {
    file: Box<dyn WriteSink>,
    fault: FaultPlan,
    written: usize,
    interrupted: bool,
}
#[cfg(test)]
impl Write for FaultFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.fault.interrupt_once && !self.interrupted {
            self.interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fault.write_zero {
            return Ok(0);
        }
        let limit = self
            .fault
            .write_after
            .unwrap_or(usize::MAX)
            .saturating_sub(self.written);
        if limit == 0 {
            return Err(io::Error::other("injected write failure"));
        }
        let chunk = if self.fault.max_chunk == 0 {
            usize::MAX
        } else {
            self.fault.max_chunk
        };
        let count = self.file.write(&buf[..buf.len().min(limit).min(chunk)])?;
        self.written += count;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
#[cfg(test)]
impl WriteSink for FaultFile {
    fn sync(&mut self) -> io::Result<()> {
        self.fault
            .sync_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.fault.sync_error {
            Err(io::Error::other("injected sync failure"))
        } else {
            self.file.sync()
        }
    }
}

#[cfg(all(test, feature = "native-host"))]
mod writer_fault_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Workspace {
        root: PathBuf,
    }
    impl Workspace {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let parent =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/writer-fault-tests");
            fs::create_dir_all(&parent).unwrap();
            let root = parent.join(format!(
                "case-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self {
                root: fs::canonicalize(root).unwrap(),
            }
        }
    }
    impl Drop for Workspace {
        fn drop(&mut self) {
            let parent = fs::canonicalize(
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/writer-fault-tests"),
            )
            .unwrap();
            assert!(self.root.starts_with(&parent) && self.root != parent);
            fs::remove_dir_all(&self.root).unwrap();
        }
    }
    fn run(
        w: &Workspace,
        plan: FaultPlan,
        body: &str,
    ) -> (
        Result<Vec<String>, crate::project::ProjectDiagnostic>,
        IoReport,
    ) {
        let s = format!(
            r#"import "std:fs" as fs;import "std:io" as io;import "std:result" as r;fn emit(root:fs.CreateDir)->r.Result<Int,fs.WriteError>{{using file=fs.open_write_new(root,"output"){{{body}}}else e{{return r.err(e);}}}}match fs.create_root(){{r.Result::Ok{{value:root}}=>{{match emit(root){{r.Result::Ok{{value:n}}=>{{print(n);}}r.Result::Err{{error:e}}=>{{print(e.created);print(e.bytes);print(e.error);}}}}}}r.Result::Err{{error:_}}=>{{assert(false);}}}}"#
        );
        let p = crate::project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), s)]),
        )
        .unwrap();
        let mut host = IoHost::new_explicit(None, Some(&w.root)).unwrap();
        host.resources.fault = Some(plan);
        let result = p.run_with_io(&mut host);
        let report = host.report().clone();
        assert_eq!(report.resources.live_handles, 0);
        assert_eq!(
            report.resources.opened_handles,
            report.resources.closed_handles
        );
        (result, report)
    }
    #[test]
    fn short_and_interrupted_native_writes_are_counted_and_finalize_once() {
        let w = Workspace::new();
        let plan = FaultPlan {
            max_chunk: 2,
            interrupt_once: true,
            ..FaultPlan::default()
        };
        let calls = plan.sync_calls.clone();
        let (r, report) = run(
            &w,
            plan,
            r#"fs.write_text(file,"abcdef")?;return r.ok(fs.finish(file)?);"#,
        );
        assert_eq!(r.unwrap(), ["6"]);
        assert_eq!(fs::read(w.root.join("output")).unwrap(), b"abcdef");
        assert_eq!(report.resources.finished_writers, 1);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn partial_write_failure_preserves_acknowledged_prefix_and_skips_later_sync() {
        let w = Workspace::new();
        let plan = FaultPlan {
            write_after: Some(3),
            sync_error: true,
            ..FaultPlan::default()
        };
        let calls = plan.sync_calls.clone();
        let (r, report) = run(
            &w,
            plan,
            r#"fs.write_text(file,"abcdef")?;return r.ok(fs.finish(file)?);"#,
        );
        assert_eq!(r.unwrap(), ["true", "3", "System{code: -1}"]);
        assert_eq!(fs::read(w.root.join("output")).unwrap(), b"abc");
        assert_eq!(report.bytes_written, 3);
        assert_eq!(report.resources.aborted_writers, 1);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn sync_failure_is_a_typed_error_with_full_bytes_and_closed_handle() {
        let w = Workspace::new();
        let plan = FaultPlan {
            sync_error: true,
            ..FaultPlan::default()
        };
        let calls = plan.sync_calls.clone();
        let (r, report) = run(
            &w,
            plan,
            r#"fs.write_text(file,"abcdef")?;return r.ok(fs.finish(file)?);"#,
        );
        assert_eq!(r.unwrap(), ["true", "6", "System{code: -1}"]);
        assert_eq!(fs::read(w.root.join("output")).unwrap(), b"abcdef");
        assert_eq!(report.resources.failed_writers, 1);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn primary_trap_is_preserved_without_invoking_a_failing_sync() {
        let w = Workspace::new();
        let plan = FaultPlan {
            sync_error: true,
            ..FaultPlan::default()
        };
        let calls = plan.sync_calls.clone();
        let (r, report) = run(
            &w,
            plan,
            r#"fs.write_text(file,"abc")?;assert(false);return r.ok(1);"#,
        );
        assert!(r.unwrap_err().diagnostic.message.contains("assertion"));
        assert_eq!(report.resources.aborted_writers, 1);
        assert_eq!(report.bytes_written, 3);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn zero_write_is_not_misreported_as_success() {
        let w = Workspace::new();
        let (r, report) = run(
            &w,
            FaultPlan {
                write_zero: true,
                ..FaultPlan::default()
            },
            r#"fs.write_text(file,"abc")?;return r.ok(fs.finish(file)?);"#,
        );
        assert_eq!(r.unwrap(), ["true", "0", "System{code: -1}"]);
        assert_eq!(report.bytes_written, 0);
        assert_eq!(report.resources.aborted_writers, 1);
    }
}

#[cfg(all(test, feature = "native-host"))]
mod writer_priority_tests {
    use super::*;
    #[test]
    fn prior_write_error_wins_over_a_configured_sync_error_when_owner_finishes() {
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/writer-priority-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!("case-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut host = IoHost::new_explicit(None, Some(&root)).unwrap();
        let fault = FaultPlan {
            write_after: Some(4),
            sync_error: true,
            ..FaultPlan::default()
        };
        let calls = fault.sync_calls.clone();
        host.resources.fault = Some(fault);
        let cap = host.create_authority().unwrap();
        let f = host.open_write_new(&cap, "output").unwrap();
        assert_eq!(host.write_text(&f, "abc"), Ok(3));
        let failed = host.write_text(&f, "def").unwrap_err();
        assert!(failed.created);
        assert_eq!(failed.bytes, 4);
        assert_eq!(host.finish_write(&f), Err(failed.clone()));
        assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
        let close = host.close_write(&f, CloseReason::Propagate, false).unwrap();
        assert_eq!(close.finalization.status, WriteStatus::Failed);
        assert_eq!(close.finalization.error, Some(failed.error));
        assert_eq!(fs::read(root.join("output")).unwrap(), b"abcd");
        drop(f);
        drop(cap);
        drop(host);
        let root = fs::canonicalize(root).unwrap();
        let parent = fs::canonicalize(parent).unwrap();
        assert!(root.starts_with(&parent) && root != parent);
        fs::remove_dir_all(root).unwrap();
    }
}
