//! Provisional structured typed execution IR. Serialized documents are queries,
//! never executable input. Only checked source can construct `CheckedIr`.
use crate::{
    analysis,
    diagnostic::{Diagnostic, Span},
    syntax::{BinaryOp, UnaryOp},
};
use serde::Serialize;
mod lower;
mod raise;
mod validate;

macro_rules! ids {($($name:ident),*)=>{$(
    #[derive(Debug,Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Serialize)]
    #[serde(transparent)]
    pub struct $name(pub u32);
    impl $name {pub(crate) fn index(self)->usize{self.0 as usize}}
)*};}
ids!(
    SourceId,
    TypeId,
    FunctionId,
    SlotId,
    NodeId,
    DeclarationId,
    FieldId,
    VariantId,
    ParameterId
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Location {
    pub source: SourceId,
    pub span: Span,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Limits {
    pub nodes: u32,
    pub types: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            nodes: 524_288,
            types: 262_144,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub nodes: u32,
    pub types: u32,
    pub type_intern_hits: u64,
    pub functions: u32,
    pub slots: u32,
    pub metadata_units: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    Standalone,
    Project,
}
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub path: String,
    pub text: String,
    pub read_only: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeclarationKind {
    Record,
    Enum,
    Opaque,
    Resource,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TypeNode {
    Int,
    Bool,
    Text,
    Unit,
    List {
        element: TypeId,
    },
    Function {
        parameters: Vec<TypeId>,
        result: TypeId,
    },
    Nominal {
        declaration: DeclarationId,
        arguments: Vec<TypeId>,
    },
    Parameter {
        parameter: ParameterId,
    },
}
#[derive(Debug, Clone, Serialize)]
pub struct Parameter {
    pub symbol: String,
    pub owner: String,
    pub index: u16,
    pub name: String,
    pub location: Location,
}
#[derive(Debug, Clone, Serialize)]
pub struct Declaration {
    pub symbol: String,
    pub name: String,
    pub runtime_name: String,
    pub kind: DeclarationKind,
    pub location: Location,
    pub parameters: Vec<ParameterId>,
    pub fields: Vec<FieldId>,
    pub variants: Vec<VariantId>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum FieldOwner {
    Record(DeclarationId),
    Variant(VariantId),
}
#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub symbol: String,
    pub name: String,
    pub owner: FieldOwner,
    pub ty: TypeId,
    pub location: Location,
}
#[derive(Debug, Clone, Serialize)]
pub struct Variant {
    pub symbol: String,
    pub name: String,
    pub declaration: DeclarationId,
    pub fields: Vec<FieldId>,
    pub location: Location,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FunctionKind {
    Script,
    Named,
    Closure,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotKind {
    Parameter,
    Local,
    Iteration,
    Pattern,
    Resource,
    Capture,
}
#[derive(Debug, Clone, Serialize)]
pub struct Slot {
    pub symbol: String,
    pub name: String,
    pub ty: TypeId,
    pub mutable: bool,
    pub kind: SlotKind,
    pub location: Location,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct IndexRange {
    pub start: u32,
    pub end: u32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Function {
    pub symbol: String,
    pub name: String,
    pub runtime_name: String,
    pub kind: FunctionKind,
    pub location: Location,
    pub creator: Option<FunctionId>,
    pub generic_parameters: Vec<ParameterId>,
    pub signature: TypeId,
    pub parameters: Vec<SlotId>,
    pub captures: Vec<SlotId>,
    pub slots: Vec<Slot>,
    pub body: NodeId,
    pub nodes: IndexRange,
    pub entry_only: bool,
    pub resource_finalizer: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct Initializer {
    pub field: FieldId,
    pub value: NodeId,
    pub site: Location,
}
#[derive(Debug, Clone, Serialize)]
pub struct Capture {
    pub source: SlotId,
    pub target: SlotId,
    pub site: Location,
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallTarget {
    Function {
        function: FunctionId,
        type_arguments: Vec<TypeId>,
    },
    Intrinsic {
        intrinsic: crate::builtins::Intrinsic,
    },
    Slot {
        slot: SlotId,
    },
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Projection {
    Index { index: NodeId },
    Field { field: FieldId, site: Location },
}
#[derive(Debug, Clone, Serialize)]
pub struct PatternBinding {
    pub field: FieldId,
    pub slot: Option<SlotId>,
    pub site: Location,
    pub field_site: Location,
}
#[derive(Debug, Clone, Serialize)]
pub struct Arm {
    pub variant: VariantId,
    pub bindings: Vec<PatternBinding>,
    pub body: NodeId,
    pub location: Location,
    pub type_site: Location,
    pub variant_site: Location,
}
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Int {
        value: i64,
    },
    Bool {
        value: bool,
    },
    Text {
        value: String,
    },
    Load {
        slot: SlotId,
        site: Location,
    },
    FunctionReference {
        function: FunctionId,
        type_arguments: Vec<TypeId>,
        site: Location,
    },
    Closure {
        function: FunctionId,
        captures: Vec<Capture>,
    },
    List {
        elements: Vec<NodeId>,
    },
    Index {
        collection: NodeId,
        index: NodeId,
    },
    Field {
        record: NodeId,
        field: FieldId,
        site: Location,
    },
    Construct {
        declaration: DeclarationId,
        fields: Vec<Initializer>,
        site: Location,
        call_syntax: bool,
    },
    Variant {
        variant: VariantId,
        fields: Vec<Initializer>,
        site: Location,
        type_site: Location,
    },
    Propagate {
        operand: NodeId,
        operator: Location,
        return_type: TypeId,
    },
    Unary {
        op: UnaryOp,
        operand: NodeId,
    },
    Binary {
        op: BinaryOp,
        left: NodeId,
        right: NodeId,
    },
    Call {
        target: CallTarget,
        arguments: Vec<NodeId>,
        site: Location,
    },
    Bind {
        slot: SlotId,
        value: NodeId,
    },
    Assign {
        slot: SlotId,
        path: Vec<Projection>,
        value: NodeId,
        site: Location,
    },
    Block {
        statements: Vec<NodeId>,
        locals: Vec<SlotId>,
    },
    Scope {
        body: NodeId,
    },
    If {
        condition: NodeId,
        then_branch: NodeId,
        else_branch: Option<NodeId>,
    },
    While {
        condition: NodeId,
        body: NodeId,
    },
    For {
        slot: SlotId,
        collection: NodeId,
        body: NodeId,
        site: Location,
    },
    Match {
        value: NodeId,
        arms: Vec<Arm>,
    },
    Using {
        slot: SlotId,
        value: NodeId,
        body: NodeId,
        error: Option<SlotId>,
        error_site: Location,
        else_body: NodeId,
        protocol: crate::stdlib::ResourceProtocol,
    },
    Break,
    Continue,
    Return {
        value: Option<NodeId>,
    },
    Discard {
        value: NodeId,
    },
}
impl Operation {
    pub fn is_expression(&self) -> bool {
        matches!(
            self,
            Self::Int { .. }
                | Self::Bool { .. }
                | Self::Text { .. }
                | Self::Load { .. }
                | Self::FunctionReference { .. }
                | Self::Closure { .. }
                | Self::List { .. }
                | Self::Index { .. }
                | Self::Field { .. }
                | Self::Construct { .. }
                | Self::Variant { .. }
                | Self::Propagate { .. }
                | Self::Unary { .. }
                | Self::Binary { .. }
                | Self::Call { .. }
        )
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct Node {
    pub owner: FunctionId,
    pub location: Location,
    pub ty: TypeId,
    pub operation: Operation,
}
#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub schema_version: String,
    pub context: Context,
    pub entry: SourceId,
    pub script: FunctionId,
    pub sources: Vec<Source>,
    pub analysis_budget: analysis::Report,
    pub limits: Limits,
    pub stats: Stats,
    pub types: Vec<TypeNode>,
    pub parameters: Vec<Parameter>,
    pub declarations: Vec<Declaration>,
    pub fields: Vec<Field>,
    pub variants: Vec<Variant>,
    pub functions: Vec<Function>,
    pub nodes: Vec<Node>,
}
#[derive(Debug)]
pub struct CheckedIr {
    document: Document,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct VmLimits {
    pub live_slots: usize,
}
impl Default for VmLimits {
    fn default() -> Self {
        Self { live_slots: 65_536 }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VmStats {
    pub live_slot_limit: usize,
    pub peak_slots: usize,
}
#[derive(Debug)]
pub struct VmRun {
    pub result: Result<Vec<String>, Error>,
    pub metrics: crate::execution::Metrics,
    pub vm: VmStats,
}
#[derive(Debug, Clone, Serialize)]
pub struct Error {
    pub path: String,
    pub diagnostic: Diagnostic,
}
impl CheckedIr {
    pub fn run(&self) -> Result<Vec<String>, Error> {
        self.run_measured_with_io(&mut crate::host_io::IoHost::default(), VmLimits::default())
            .result
    }
    pub fn run_measured_with_io(
        &self,
        host: &mut crate::host_io::IoHost,
        limits: VmLimits,
    ) -> VmRun {
        crate::runtime::execute_ir(&self.document, host, limits)
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn validate(&self) -> Result<(), Error> {
        validate::validate(&self.document)
    }
    /// Lowering oracle: reconstruct the runtime AST from IR only, then execute
    /// the existing reference interpreter. This is not an IR VM/backend.
    pub fn run_reference(&self) -> Result<Vec<String>, Error> {
        self.run_reference_measured_with_io(&mut crate::host_io::IoHost::default())
            .result
    }
    pub fn run_reference_measured_with_io(
        &self,
        host: &mut crate::host_io::IoHost,
    ) -> crate::execution::MeasuredRun<Error> {
        match raise::raise(&self.document) {
            Err(error) => crate::execution::MeasuredRun {
                result: Err(error),
                metrics: crate::execution::Metrics::default(),
            },
            Ok(raised) => {
                let measured = crate::runtime::execute_measured(&raised.program, host);
                crate::execution::MeasuredRun {
                    result: measured.result.map_err(|d| raised.error(&self.document, d)),
                    metrics: measured.metrics,
                }
            }
        }
    }
}
pub(crate) fn standalone(
    compilation: &crate::Compilation,
    limits: Limits,
) -> Result<CheckedIr, Error> {
    lower::lower(
        Context::Standalone,
        "<source>",
        vec![(
            "<source>",
            &compilation.syntax.program,
            &compilation.semantic,
            compilation.source(),
        )],
        compilation.analysis_budget(),
        limits,
    )
}
pub(crate) fn project(
    compilation: &crate::project::ProjectCompilation,
    limits: Limits,
) -> Result<CheckedIr, Error> {
    lower::lower(
        Context::Project,
        compilation.entry(),
        compilation
            .modules()
            .iter()
            .map(|(path, m)| {
                (
                    path.as_str(),
                    &m.syntax().program,
                    m.semantic(),
                    m.syntax().source.as_str(),
                )
            })
            .collect(),
        compilation.analysis_budget(),
        limits,
    )
}
fn failure(
    sources: &[Source],
    location: Location,
    code: &str,
    message: impl Into<String>,
) -> Error {
    Error {
        path: sources
            .get(location.source.index())
            .map_or("<source>", |s| s.path.as_str())
            .into(),
        diagnostic: Diagnostic::new(code, message, location.span),
    }
}

/// Structural/type agreement audit only; never promotes a document to checked execution.
pub fn validate_document(document: &Document) -> Result<(), Error> {
    validate::validate(document)
}
