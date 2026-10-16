//! Provisional host startup/clock adapters, separate from language metering.
//! The unknown Wasm target requires a real host clock; it has no implicit
//! filesystem, process driver or thread runtime. Exported guest execution and
//! its stack provisioning are separate from this compilation foundation.

#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
pub(super) fn with_stack<T: Send>(work: impl FnOnce() -> T + Send) -> std::io::Result<T> {
    // Windows main threads can exhaust their default stack before the logical
    // depth guard in debug builds. Preserve the existing native worker budget.
    const RUNTIME_STACK_BYTES: usize = 16 * 1_048_576;
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("origin-runtime".into())
            .stack_size(RUNTIME_STACK_BYTES)
            .spawn_scoped(scope, work)
            .map(|thread| match thread.join() {
                Ok(value) => value,
                Err(panic) => std::panic::resume_unwind(panic),
            })
    })
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub(super) fn with_stack<T>(work: impl FnOnce() -> T) -> std::io::Result<T> {
    Ok(work())
}

#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
pub(super) struct Timer(std::time::Instant);

#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
impl Timer {
    pub(super) fn start() -> Self {
        Self(std::time::Instant::now())
    }
    pub(super) fn elapsed_ns(self) -> u64 {
        self.0.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
    }
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
#[link(wasm_import_module = "origin_host")]
unsafe extern "C" {
    // Provisional host ABI: i64/u64 results require a JavaScript BigInt. The
    // trusted host supplies monotonic nanosecond timestamps, not source input.
    fn monotonic_ns() -> u64;
}

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub(super) struct Timer(u64);

#[cfg(all(target_family = "wasm", target_os = "unknown"))]
impl Timer {
    pub(super) fn start() -> Self {
        // SAFETY: the fixed imported function has no pointers or ownership
        // transfer. Its trusted host binding must implement the declared clock.
        Self(unsafe { monotonic_ns() })
    }
    pub(super) fn elapsed_ns(self) -> u64 {
        // SAFETY: same fixed scalar-only host import as start().
        let now = unsafe { monotonic_ns() };
        now.checked_sub(self.0)
            .expect("origin_host.monotonic_ns moved backwards")
    }
}
