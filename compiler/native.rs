//! Reversible native Rust-source lowering, separate from the semantic wire.
use crate::ir::{CheckedIr, Error};
use serde::Serialize;
pub(crate) mod emit;
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Limits {
    /// Trusted hosts may lower this bound; the source contract caps it at 32 MiB.
    pub source_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            source_bytes: 32 * 1_048_576,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct Artifact {
    pub schema_version: String,
    pub runtime_abi: String,
    pub rust_source: String,
    pub limits: Limits,
}
impl CheckedIr {
    pub fn emit_native(&self) -> Result<Artifact, Error> {
        self.emit_native_with_limits(Limits::default())
    }
    pub fn emit_native_with_limits(&self, limits: Limits) -> Result<Artifact, Error> {
        emit::emit(self.document(), limits)
    }
}
