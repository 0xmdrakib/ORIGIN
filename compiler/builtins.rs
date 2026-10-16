//! Closed, versioned intrinsic contracts. These are not user-defined generics
//! or a production standard-library/foreign-function mechanism.
use crate::syntax::Type;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intrinsic {
    Print,
    Len,
    Push,
    Slice,
    Range,
    Split,
    Join,
    Trim,
    ParseInt,
    ToText,
    Assert,
    IoRead,
    IoWriteNew,
    FsReadRoot,
    FsCreateRoot,
    FsReadScope,
    FsCreateScope,
    FsReadText,
    FsWriteTextNew,
    FsOpenRead,
    FsReadLine,
    FsOpenWrite,
    FsWriteText,
    FsFinishWrite,
    ListMap,
    ListFilter,
    ListFold,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum TypeRule {
    Exact(Type),
    Printable,
    Collection,
    List,
    Argument(usize),
    Element(usize),
    Return(usize),
    ListOf(Box<TypeRule>),
    Callable {
        parameters: Vec<TypeRule>,
        result: Box<TypeRule>,
    },
}
#[derive(Debug, Clone, Serialize)]
pub struct BuiltinContract {
    pub intrinsic: Intrinsic,
    pub parameters: Vec<TypeRule>,
    pub result: TypeRule,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub callbacks: Vec<usize>,
}
impl Intrinsic {
    pub const ALL: &'static [Self] = &[
        Self::Print,
        Self::Len,
        Self::Push,
        Self::Slice,
        Self::Range,
        Self::Split,
        Self::Join,
        Self::Trim,
        Self::ParseInt,
        Self::ToText,
        Self::Assert,
        Self::IoRead,
        Self::IoWriteNew,
        Self::FsReadRoot,
        Self::FsCreateRoot,
        Self::FsReadScope,
        Self::FsCreateScope,
        Self::FsReadText,
        Self::FsWriteTextNew,
        Self::FsOpenRead,
        Self::FsReadLine,
        Self::FsOpenWrite,
        Self::FsWriteText,
        Self::FsFinishWrite,
        Self::ListMap,
        Self::ListFilter,
        Self::ListFold,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Print => "print",
            Self::Len => "len",
            Self::Push => "push",
            Self::Slice => "slice",
            Self::Range => "range",
            Self::Split => "split",
            Self::Join => "join",
            Self::Trim => "trim",
            Self::ParseInt => "parse_int",
            Self::ToText => "to_text",
            Self::Assert => "assert",
            Self::ListMap => "_origin_list_map",
            Self::ListFilter => "_origin_list_filter",
            Self::ListFold => "_origin_list_fold",
            Self::FsReadRoot => "_origin_fs_read_root",
            Self::FsCreateRoot => "_origin_fs_create_root",
            Self::FsReadScope => "_origin_fs_read_scope",
            Self::FsCreateScope => "_origin_fs_create_scope",
            Self::FsReadText => "_origin_fs_read_text",
            Self::FsWriteTextNew => "_origin_fs_write_text_new",
            Self::FsOpenRead => "_origin_fs_open_read",
            Self::FsReadLine => "_origin_fs_read_line",
            Self::FsOpenWrite => "_origin_fs_open_write",
            Self::FsWriteText => "_origin_fs_write_text",
            Self::FsFinishWrite => "_origin_fs_finish_write",
            Self::IoRead => "_origin_io_read",
            Self::IoWriteNew => "_origin_io_write_new",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|i| i.name() == name)
    }
    pub fn host_private(self) -> bool {
        self.private_module().is_some()
    }
    pub fn private_module(self) -> Option<&'static str> {
        match self {
            Self::IoRead | Self::IoWriteNew => Some(crate::stdlib::IO_KEY),
            Self::ListMap | Self::ListFilter | Self::ListFold => Some(crate::stdlib::LIST_KEY),
            Self::FsReadRoot
            | Self::FsCreateRoot
            | Self::FsReadScope
            | Self::FsCreateScope
            | Self::FsReadText
            | Self::FsWriteTextNew
            | Self::FsOpenRead
            | Self::FsReadLine
            | Self::FsOpenWrite
            | Self::FsWriteText
            | Self::FsFinishWrite => Some(crate::stdlib::FS_KEY),
            _ => None,
        }
    }
    pub fn contract(self) -> BuiltinContract {
        use TypeRule::*;
        let (parameters, result) = match self {
            Self::Print => (vec![Printable], Exact(Type::Unit)),
            Self::ToText => (vec![Printable], Exact(Type::Text)),
            Self::Len => (vec![Collection], Exact(Type::Int)),
            Self::Push => (vec![List, Element(0)], Argument(0)),
            Self::Slice => (
                vec![Collection, Exact(Type::Int), Exact(Type::Int)],
                Argument(0),
            ),
            Self::Range => (
                vec![Exact(Type::Int), Exact(Type::Int)],
                Exact(Type::List(Box::new(Type::Int))),
            ),
            Self::Split => (
                vec![Exact(Type::Text), Exact(Type::Text)],
                Exact(Type::List(Box::new(Type::Text))),
            ),
            Self::Join => (
                vec![Exact(Type::List(Box::new(Type::Text))), Exact(Type::Text)],
                Exact(Type::Text),
            ),
            Self::Trim => (vec![Exact(Type::Text)], Exact(Type::Text)),
            Self::ParseInt => (vec![Exact(Type::Text)], Exact(Type::Int)),
            Self::Assert => (vec![Exact(Type::Bool)], Exact(Type::Unit)),
            Self::ListMap => (
                vec![
                    List,
                    Callable {
                        parameters: vec![Element(0)],
                        result: Box::new(Return(1)),
                    },
                ],
                ListOf(Box::new(Return(1))),
            ),
            Self::ListFilter => (
                vec![
                    List,
                    Callable {
                        parameters: vec![Element(0)],
                        result: Box::new(Exact(Type::Bool)),
                    },
                ],
                Argument(0),
            ),
            Self::ListFold => (
                vec![
                    List,
                    Argument(1),
                    Callable {
                        parameters: vec![Argument(1), Element(0)],
                        result: Box::new(Argument(1)),
                    },
                ],
                Argument(1),
            ),
            Self::FsReadRoot | Self::FsCreateRoot => (
                vec![],
                Exact(crate::stdlib::result_type(
                    crate::stdlib::fs_type(if self == Self::FsReadRoot {
                        "ReadDir"
                    } else {
                        "CreateDir"
                    }),
                    crate::stdlib::io_type("Error"),
                )),
            ),
            Self::FsReadScope | Self::FsCreateScope => {
                let ty = crate::stdlib::fs_type(if self == Self::FsReadScope {
                    "ReadDir"
                } else {
                    "CreateDir"
                });
                (
                    vec![Exact(ty.clone()), Exact(Type::Text)],
                    Exact(crate::stdlib::result_type(
                        ty,
                        crate::stdlib::io_type("Error"),
                    )),
                )
            }
            Self::FsReadText => (
                vec![Exact(crate::stdlib::fs_type("ReadDir")), Exact(Type::Text)],
                Exact(crate::stdlib::result_type(
                    Type::Text,
                    crate::stdlib::io_type("Error"),
                )),
            ),
            Self::FsWriteTextNew => (
                vec![
                    Exact(crate::stdlib::fs_type("CreateDir")),
                    Exact(Type::Text),
                    Exact(Type::Text),
                ],
                Exact(crate::stdlib::result_type(
                    Type::Int,
                    crate::stdlib::fs_type("WriteError"),
                )),
            ),
            Self::FsOpenRead => (
                vec![Exact(crate::stdlib::fs_type("ReadDir")), Exact(Type::Text)],
                Exact(crate::stdlib::fs_type("ReadOpenResult")),
            ),
            Self::FsReadLine => (
                vec![Exact(crate::stdlib::fs_type("ReadFile"))],
                Exact(crate::stdlib::result_type(
                    crate::stdlib::fs_type("TextLine"),
                    crate::stdlib::io_type("Error"),
                )),
            ),
            Self::FsOpenWrite => (
                vec![
                    Exact(crate::stdlib::fs_type("CreateDir")),
                    Exact(Type::Text),
                ],
                Exact(crate::stdlib::fs_type("WriteOpenResult")),
            ),
            Self::FsWriteText => (
                vec![
                    Exact(crate::stdlib::fs_type("WriteFile")),
                    Exact(Type::Text),
                ],
                Exact(crate::stdlib::result_type(
                    Type::Int,
                    crate::stdlib::fs_type("WriteError"),
                )),
            ),
            Self::FsFinishWrite => (
                vec![Exact(crate::stdlib::fs_type("WriteFile"))],
                Exact(crate::stdlib::result_type(
                    Type::Int,
                    crate::stdlib::fs_type("WriteError"),
                )),
            ),
            Self::IoRead => (
                vec![Exact(Type::Text)],
                Exact(crate::stdlib::io_type("ReadResult")),
            ),
            Self::IoWriteNew => (
                vec![Exact(Type::Text), Exact(Type::Text)],
                Exact(crate::stdlib::io_type("WriteResult")),
            ),
        };
        BuiltinContract {
            intrinsic: self,
            parameters,
            result,
            callbacks: match self {
                Self::ListMap | Self::ListFilter => vec![1],
                Self::ListFold => vec![2],
                _ => Vec::new(),
            },
        }
    }
}
