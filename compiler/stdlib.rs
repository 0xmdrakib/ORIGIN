//! Loader-owned ORIGIN source; not a package resolver or permanent foreign ABI.
use crate::syntax::Type;

pub const IO_KEY: &str = "std:io";
pub const IO_URI: &str = "origin-stdlib:/io.origin";
pub const IO_SOURCE: &str = include_str!("stdlib/io.origin");

pub(crate) fn io_type(name: &str) -> Type {
    let start = IO_SOURCE
        .find(&format!("enum {name} {{"))
        .expect("bundled IO result declaration")
        + "enum ".len();
    Type::Enum {
        id: format!("{IO_KEY}#s{start}"),
        name: format!("{IO_KEY}::{name}"),
        arguments: Vec::new(),
    }
}

pub const RESULT_KEY: &str = "std:result";
pub const RESULT_URI: &str = "origin-stdlib:/result.origin";
pub const RESULT_SOURCE: &str = include_str!("stdlib/result.origin");
pub(crate) const RESULT_RUNTIME_NAME: &str = "std:result#Result";

#[derive(Clone, Copy)]
pub struct Module {
    pub key: &'static str,
    pub uri: &'static str,
    pub source: &'static str,
}
pub const LIST_KEY: &str = "std:list";
pub const LIST_URI: &str = "origin-stdlib:/list.origin";
pub const LIST_SOURCE: &str = include_str!("stdlib/list.origin");
pub const MODULES: [Module; 5] = [
    Module {
        key: "std:number",
        uri: "origin-stdlib:/number.origin",
        source: include_str!("stdlib/number.origin"),
    },
    Module {
        key: LIST_KEY,
        uri: LIST_URI,
        source: LIST_SOURCE,
    },
    Module {
        key: IO_KEY,
        uri: IO_URI,
        source: IO_SOURCE,
    },
    Module {
        key: RESULT_KEY,
        uri: RESULT_URI,
        source: RESULT_SOURCE,
    },
    Module {
        key: FS_KEY,
        uri: FS_URI,
        source: FS_SOURCE,
    },
];
pub fn module(key: &str) -> Option<Module> {
    MODULES.iter().find(|m| m.key == key).copied()
}
pub fn from_uri(uri: &str) -> Option<Module> {
    MODULES.iter().find(|m| m.uri == uri).copied()
}
pub(crate) fn result_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        let syntax = crate::parse(RESULT_SOURCE).expect("compiler-owned Result source parses");
        let declaration = syntax
            .program
            .enums
            .iter()
            .find(|e| e.name.text == "Result")
            .expect("standard Result declaration");
        format!("{RESULT_KEY}#s{}", declaration.name.span.start)
    })
    .as_str()
}
pub(crate) fn result_type(value: Type, error: Type) -> Type {
    Type::Enum {
        id: result_id().into(),
        name: format!("{RESULT_KEY}::Result"),
        arguments: vec![value, error],
    }
}
pub(crate) fn result_arguments(ty: &Type) -> Option<(&Type, &Type)> {
    match ty {
        Type::Enum { id, arguments, .. } if id == result_id() && arguments.len() == 2 => {
            Some((&arguments[0], &arguments[1]))
        }
        _ => None,
    }
}

pub const FS_KEY: &str = "std:fs";

pub const FS_URI: &str = "origin-stdlib:/fs.origin";
pub const FS_SOURCE: &str = include_str!("stdlib/fs.origin");
fn fs_ids() -> &'static std::collections::BTreeMap<String, usize> {
    static IDS: std::sync::OnceLock<std::collections::BTreeMap<String, usize>> =
        std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let syntax = crate::parse(FS_SOURCE).expect("compiler-owned filesystem source parses");
        syntax
            .program
            .opaques
            .iter()
            .map(|o| (o.name.text.clone(), o.name.span.start))
            .chain(
                syntax
                    .program
                    .records
                    .iter()
                    .map(|r| (r.name.text.clone(), r.name.span.start)),
            )
            .chain(
                syntax
                    .program
                    .resources
                    .iter()
                    .map(|r| (r.name.text.clone(), r.name.span.start)),
            )
            .chain(
                syntax
                    .program
                    .enums
                    .iter()
                    .map(|r| (r.name.text.clone(), r.name.span.start)),
            )
            .collect()
    })
}
pub(crate) fn fs_type(name: &str) -> Type {
    let id = format!("{FS_KEY}#s{}", fs_ids()[name]);
    let qualified = format!("{FS_KEY}::{name}");
    if matches!(name, "WriteError" | "TextLine") {
        Type::Record {
            id,
            name: qualified,
            arguments: Vec::new(),
        }
    } else if matches!(name, "ReadFile" | "WriteFile") {
        Type::Resource {
            id,
            name: qualified,
        }
    } else if matches!(name, "ReadOpenResult" | "WriteOpenResult") {
        Type::Enum {
            id,
            name: qualified,
            arguments: Vec::new(),
        }
    } else {
        Type::Opaque {
            id,
            name: qualified,
        }
    }
}
pub(crate) fn bootstrap_name(name: &str) -> bool {
    matches!(name, "std:fs#read_root" | "std:fs#create_root")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceProtocol {
    Read,
    Write,
}
impl ResourceProtocol {
    pub(crate) fn resource_type(self) -> Type {
        fs_type(if self == Self::Read {
            "ReadFile"
        } else {
            "WriteFile"
        })
    }
    pub(crate) fn error_type(self) -> Type {
        if self == Self::Read {
            io_type("Error")
        } else {
            fs_type("WriteError")
        }
    }
    pub(crate) fn finalization(self) -> &'static str {
        if self == Self::Read {
            "none"
        } else {
            "explicit_finish_before_success"
        }
    }
    pub(crate) fn close_target(self) -> &'static str {
        if self == Self::Read {
            "implicit:close_read"
        } else {
            "implicit:close_write"
        }
    }
}
pub(crate) fn resource_protocol(ty: &Type) -> Option<ResourceProtocol> {
    static IDS: std::sync::OnceLock<[String; 2]> = std::sync::OnceLock::new();
    let Type::Enum { id, .. } = ty else {
        return None;
    };
    let ids = IDS.get_or_init(|| {
        [
            format!("{FS_KEY}#s{}", fs_ids()["ReadOpenResult"]),
            format!("{FS_KEY}#s{}", fs_ids()["WriteOpenResult"]),
        ]
    });
    if id == &ids[0] {
        Some(ResourceProtocol::Read)
    } else if id == &ids[1] {
        Some(ResourceProtocol::Write)
    } else {
        None
    }
}
pub(crate) fn resource_result(ty: &Type) -> bool {
    resource_protocol(ty).is_some()
}
