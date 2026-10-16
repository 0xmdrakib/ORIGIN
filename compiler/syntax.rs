use crate::diagnostic::Span;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Type {
    Int,
    Bool,
    Text,
    Unit,
    List(Box<Type>),
    Function {
        parameters: Vec<Type>,
        result: Box<Type>,
    },
    Named {
        name: Name,
        qualifier: Option<Name>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<Type>,
    },
    Record {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<Type>,
    },
    Enum {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<Type>,
    },
    Parameter {
        id: String,
        owner: String,
        index: u16,
        name: String,
    },
    Opaque {
        id: String,
        name: String,
    },
    Resource {
        id: String,
        name: String,
    },
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::List(element) => write!(f, "List<{element}>"),
            Self::Function { parameters, result } => {
                write!(f, "Fn(")?;
                for (index, parameter) in parameters.iter().enumerate() {
                    if index != 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{parameter}")?;
                }
                write!(f, ") -> {result}")
            }
            Self::Named {
                name,
                qualifier,
                arguments,
            } => {
                if let Some(q) = qualifier {
                    write!(f, "{}.", q.text)?;
                }
                write!(f, "{}", name.text)?;
                display_arguments(f, arguments)
            }
            Self::Record {
                name, arguments, ..
            }
            | Self::Enum {
                name, arguments, ..
            } => {
                write!(f, "{name}")?;
                display_arguments(f, arguments)
            }
            Self::Parameter { name, .. } => write!(f, "{name}"),
            Self::Opaque { name, .. } | Self::Resource { name, .. } => write!(f, "{name}"),
            _ => write!(f, "{self:?}"),
        }
    }
}
fn display_arguments(f: &mut std::fmt::Formatter<'_>, arguments: &[Type]) -> std::fmt::Result {
    if !arguments.is_empty() {
        write!(f, "<")?;
        for (i, argument) in arguments.iter().enumerate() {
            if i != 0 {
                write!(f, ", ")?;
            }
            write!(f, "{argument}")?;
        }
        write!(f, ">")?;
    }
    Ok(())
}
impl Type {
    pub fn depth(&self) -> usize {
        match self {
            Self::List(t) => 1 + t.depth(),
            Self::Function { parameters, result } => {
                1 + parameters
                    .iter()
                    .map(Type::depth)
                    .chain([result.depth()])
                    .max()
                    .unwrap_or(0)
            }
            Self::Named { arguments, .. }
            | Self::Record { arguments, .. }
            | Self::Enum { arguments, .. } => {
                arguments.iter().map(|t| 1 + t.depth()).max().unwrap_or(0)
            }
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Program {
    pub span: Span,
    pub imports: Vec<Import>,
    pub functions: Vec<Function>,
    pub records: Vec<RecordDecl>,
    pub enums: Vec<EnumDecl>,
    pub opaques: Vec<OpaqueDecl>,
    pub resources: Vec<OpaqueDecl>,
    pub statements: Vec<Stmt>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpaqueDecl {
    pub name: Name,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordDecl {
    pub name: Name,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub type_parameters: Vec<Name>,
    pub fields: Vec<RecordField>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordField {
    pub name: Name,
    pub ty: Type,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnumDecl {
    pub name: Name,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub type_parameters: Vec<Name>,
    pub variants: Vec<VariantDecl>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct VariantDecl {
    pub name: Name,
    pub fields: Vec<RecordField>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct VariantPattern {
    pub enum_name: Name,
    pub qualifier: Option<Name>,
    pub variant: Name,
    pub fields: Vec<PatternField>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PatternField {
    pub name: Name,
    pub binding: Name,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchArm {
    pub pattern: VariantPattern,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Projection {
    Index { index: Expr },
    Field { name: Name },
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldInitializer {
    pub name: Name,
    pub value: Expr,
}

#[derive(Debug, Clone, Serialize)]
pub struct Import {
    pub path: String,
    pub path_span: Span,
    pub alias: Name,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Function {
    pub name: Name,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub type_parameters: Vec<Name>,
    pub params: Vec<Param>,
    pub result: Type,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Param {
    pub name: Name,
    pub ty: Type,
}

#[derive(Debug, Clone, Serialize)]
pub struct Closure {
    pub keyword: Span,
    pub captures: Vec<Name>,
    pub params: Vec<Param>,
    pub result: Type,
    pub body: Block,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Using {
    pub name: Name,
    pub value: Expr,
    pub body: Block,
    pub error: Name,
    pub else_body: Block,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StmtKind {
    Using {
        #[serde(flatten)]
        data: Box<Using>,
    },
    Binding {
        name: Name,
        mutable: bool,
        annotation: Option<Type>,
        value: Expr,
    },
    Assign {
        name: Name,
        path: Vec<Projection>,
        value: Expr,
    },
    Block {
        body: Block,
    },
    If {
        condition: Expr,
        then_branch: Block,
        else_branch: Option<Box<Stmt>>,
    },
    While {
        condition: Expr,
        body: Block,
    },
    For {
        name: Name,
        collection: Expr,
        body: Block,
    },
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
    },
    Break,
    Continue,
    Return {
        value: Option<Expr>,
    },
    Expression {
        value: Expr,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    #[serde(skip)]
    pub(crate) depth: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExprKind {
    Closure {
        #[serde(flatten)]
        data: Box<Closure>,
    },
    FunctionReference {
        callee: Name,
        qualifier: Option<Name>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        type_arguments: Vec<Type>,
    },
    Int {
        value: i64,
    },
    Bool {
        value: bool,
    },
    Text {
        value: String,
    },
    List {
        elements: Vec<Expr>,
    },
    Index {
        collection: Box<Expr>,
        index: Box<Expr>,
    },
    Field {
        record: Box<Expr>,
        name: Name,
    },
    Propagate {
        operand: Box<Expr>,
        operator: Span,
    },
    Construct {
        callee: Name,
        qualifier: Option<Name>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        type_arguments: Vec<Type>,
        fields: Vec<FieldInitializer>,
    },
    Variant {
        enum_name: Name,
        qualifier: Option<Name>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        type_arguments: Vec<Type>,
        variant: Name,
        fields: Vec<FieldInitializer>,
    },
    Name {
        name: Name,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Call {
        callee: Name,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        type_arguments: Vec<Type>,
        #[serde(skip_serializing_if = "Option::is_none")]
        qualifier: Option<Name>,
        arguments: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnaryOp {
    Negate,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    And,
    Or,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}
