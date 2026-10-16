//! Provisional compiled Wasm source and one-shot data mailbox, not an IR loader.
use crate::{
    ir::{CheckedIr, Error},
    native::{self, Limits},
};
use serde::Serialize;

pub const SOURCE_SCHEMA: &str = "origin.wasm/0.1";
pub const HOST_ABI: &str = "origin.wasm-host/1";
pub const RESULT_SCHEMA: &str = "origin.wasm-result/0.1";
pub const RUNTIME_ABI: &str = "origin.native-runtime/2";
pub const TEST_HOOKS: bool = cfg!(feature = "wasm-test-hooks");
pub const RESPONSE_BYTES: usize = 64 * 1_048_576;
pub const STACK_BYTES: usize = 16 * 1_048_576;
pub const MAX_MEMORY_BYTES: usize = 512 * 1_048_576;

#[path = "runtime/wasm.rs"]
pub mod mailbox;

#[derive(Debug, Serialize)]
pub struct ArtifactLimits {
    pub source_bytes: String,
    pub request_bytes: String,
    pub response_bytes: String,
    pub stack_bytes: String,
    pub max_memory_bytes: String,
}
#[derive(Debug, Serialize)]
pub struct Artifact {
    pub schema_version: &'static str,
    pub runtime_abi: &'static str,
    pub host_abi: &'static str,
    pub target: &'static str,
    pub test_hooks: bool,
    pub rust_source: String,
    pub limits: ArtifactLimits,
}
impl CheckedIr {
    pub fn emit_wasm(&self) -> Result<Artifact, Error> {
        self.emit_wasm_with_limits(Limits::default())
    }
    pub fn emit_wasm_with_limits(&self, limits: Limits) -> Result<Artifact, Error> {
        let rust_source = native::emit::source(self.document(), limits, native::emit::Entry::Wasm)?;
        Ok(Artifact {
            schema_version: SOURCE_SCHEMA,
            runtime_abi: RUNTIME_ABI,
            host_abi: HOST_ABI,
            target: "wasm32-unknown-unknown",
            test_hooks: TEST_HOOKS,
            rust_source,
            limits: ArtifactLimits {
                source_bytes: limits.source_bytes.to_string(),
                request_bytes: crate::virtual_io::REQUEST_BYTES.to_string(),
                response_bytes: RESPONSE_BYTES.to_string(),
                stack_bytes: STACK_BYTES.to_string(),
                max_memory_bytes: MAX_MEMORY_BYTES.to_string(),
            },
        })
    }
}

// No caller pointer, run length, allocation/free pair, reset, argv or driver.
// The wrapper's state belongs to one instantiated module and admits one run.
pub(crate) const ENTRY_SOURCE: &str = r#"#[cfg(not(all(target_arch="wasm32",target_os="unknown")))]
compile_error!("ORIGIN Wasm source requires wasm32-unknown-unknown");
static MAILBOX: origin_lang::wasm::mailbox::Mailbox = origin_lang::wasm::mailbox::Mailbox::new();
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_abi()->u32{1}
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_request_begin(length:u32)->u32{MAILBOX.request_begin(length)}
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_request_ptr()->u32{MAILBOX.request_ptr()}
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_run()->u32{MAILBOX.run(&PROGRAM)}
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_response_ptr()->u32{MAILBOX.response_ptr()}
#[unsafe(no_mangle)] pub extern "C" fn origin_wasm_response_len()->u32{MAILBOX.response_len()}
"#;
