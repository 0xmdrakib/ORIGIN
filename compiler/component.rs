//! Provisional checked component exports. JSON manifests describe compiled
//! authority; only checked project source constructs the private export plan.
use crate::{
    diagnostic::Span,
    ir::{self, CheckedIr, Error},
    native_runtime::Program,
    project::ProjectCompilation,
};
use serde::Serialize;

mod eligibility;
pub const SOURCE_SCHEMA: &str = "origin.component/0.1";
pub const MANIFEST_SCHEMA: &str = "origin.component-manifest/0.1";
pub const HOST_ABI: &str = "origin.component-host/1";
pub const RUNTIME_ABI: &str = "origin.native-runtime/2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Init,
    Update,
    View,
}
impl Role {
    pub const ALL: [Self; 3] = [Self::Init, Self::Update, Self::View];
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Update => "update",
            Self::View => "view",
        }
    }
}
// Trusted generated Rust only. Deliberately no Deserialize implementation.
pub struct Bundle {
    pub program: &'static Program,
    pub types: &'static [DataType],
    pub exports: &'static [Export],
}
#[derive(Debug)]
pub enum DataType {
    Int,
    Bool,
    Text,
    Unit,
    List(u32),
    Record {
        runtime_name: &'static str,
        fields: &'static [Field],
    },
    Enum {
        runtime_name: &'static str,
        variants: &'static [Variant],
    },
}
#[derive(Debug)]
pub struct Field {
    pub name: &'static str,
    pub type_id: u32,
}
#[derive(Debug)]
pub struct Variant {
    pub name: &'static str,
    pub fields: &'static [Field],
}
#[derive(Debug)]
pub struct Export {
    pub role: Role,
    pub function: u32,
    pub parameters: &'static [u32],
    pub result: u32,
    pub span: Span,
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub descriptor_nodes: usize,
    pub descriptor_work: usize,
    pub source_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            descriptor_nodes: 4096,
            descriptor_work: 65536,
            source_bytes: crate::native::Limits::default().source_bytes,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct ManifestLimits {
    pub descriptor_nodes: String,
    pub descriptor_work: String,
    pub source_bytes: String,
    pub request_bytes: String,
    pub response_bytes: String,
    pub stack_bytes: String,
    pub max_memory_bytes: String,
    pub value_depth: String,
    pub value_nodes: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Models {
    pub props: String,
    pub state: String,
    pub event: String,
    pub view: String,
    pub error: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct DataField {
    pub name: String,
    pub type_id: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct DataVariant {
    pub name: String,
    pub fields: Vec<DataField>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ManifestType {
    Int {
        id: String,
    },
    Bool {
        id: String,
    },
    Text {
        id: String,
    },
    Unit {
        id: String,
    },
    List {
        id: String,
        element: String,
    },
    Record {
        id: String,
        declaration: String,
        arguments: Vec<String>,
        runtime_name: String,
        fields: Vec<DataField>,
    },
    Enum {
        id: String,
        declaration: String,
        arguments: Vec<String>,
        runtime_name: String,
        variants: Vec<DataVariant>,
    },
}
#[derive(Debug, Clone, Serialize)]
pub struct ManifestSpan {
    pub start: String,
    pub end: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct ManifestExport {
    pub role: Role,
    pub function: String,
    pub symbol: String,
    pub path: String,
    pub span: ManifestSpan,
    pub parameters: Vec<String>,
    pub result: String,
    pub transitive_effects: Vec<crate::effects::Effect>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Manifest {
    pub schema_version: &'static str,
    pub host_abi: &'static str,
    pub runtime_abi: &'static str,
    pub context: &'static str,
    pub entry: String,
    pub sources: Vec<ir::Source>,
    pub models: Models,
    pub types: Vec<ManifestType>,
    pub exports: Vec<ManifestExport>,
    pub limits: ManifestLimits,
}
#[derive(Debug, Serialize)]
pub struct Artifact {
    pub schema_version: &'static str,
    pub host_abi: &'static str,
    pub runtime_abi: &'static str,
    pub target: &'static str,
    pub test_hooks: bool,
    pub rust_source: String,
    pub manifest: Manifest,
}
#[derive(Debug)]
pub struct CheckedExports {
    ir: CheckedIr,
    manifest: Manifest,
    limits: Limits,
}
impl CheckedExports {
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    pub fn emit_wasm(&self) -> Result<Artifact, Error> {
        self.emit(true)
    }
    pub fn emit_native(&self) -> Result<Artifact, Error> {
        self.emit(false)
    }
    fn emit(&self, wasm: bool) -> Result<Artifact, Error> {
        let rust_source = crate::native::emit::component_source(
            self.ir.document(),
            self.limits.source_bytes,
            self,
            wasm,
        )?;
        Ok(Artifact {
            schema_version: SOURCE_SCHEMA,
            host_abi: HOST_ABI,
            runtime_abi: RUNTIME_ABI,
            target: if wasm {
                "wasm32-unknown-unknown"
            } else {
                "native"
            },
            test_hooks: false,
            rust_source,
            manifest: self.manifest.clone(),
        })
    }
}
impl ProjectCompilation {
    pub fn component_exports(&self) -> Result<CheckedExports, Error> {
        self.component_exports_with_limits(Limits::default())
    }
    pub fn component_exports_with_limits(&self, limits: Limits) -> Result<CheckedExports, Error> {
        let ir = self.lower_ir()?;
        let manifest = eligibility::check(ir.document(), &self.effects(), limits)?;
        Ok(CheckedExports {
            ir,
            manifest,
            limits,
        })
    }
}

pub(crate) const WASM_ENTRY: &str = r#"#[cfg(not(all(target_arch="wasm32",target_os="unknown")))]
compile_error!("ORIGIN component source requires wasm32-unknown-unknown");
const _: () = assert!(!origin_lang::wasm::TEST_HOOKS);
static MAILBOX: origin_lang::native_runtime::component::Mailbox = origin_lang::native_runtime::component::Mailbox::new();
#[unsafe(no_mangle)] pub extern "C" fn origin_component_abi()->u32{1}
#[unsafe(no_mangle)] pub extern "C" fn origin_component_request_begin(length:u32)->u32{MAILBOX.request_begin(length)}
#[unsafe(no_mangle)] pub extern "C" fn origin_component_request_ptr()->u32{MAILBOX.request_ptr()}
#[unsafe(no_mangle)] pub extern "C" fn origin_component_run()->u32{MAILBOX.run(&BUNDLE)}
#[unsafe(no_mangle)] pub extern "C" fn origin_component_response_ptr()->u32{MAILBOX.response_ptr()}
#[unsafe(no_mangle)] pub extern "C" fn origin_component_response_len()->u32{MAILBOX.response_len()}
"#;
