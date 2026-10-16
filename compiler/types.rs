//! Resolve nominal record/enum headers/signatures before checking any function body.
//! References are finite IDs; recursive definitions are never textually expanded.
use crate::builtins::Intrinsic;
use crate::diagnostic::{Diagnostic, Span};
use crate::semantic::{ModuleInterface, Symbol, SymbolKind};
use crate::syntax::{Name, Program, Type};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const FIELD_LIMIT: usize = 1024;

pub(crate) struct RecordInfo {
    pub fields: BTreeMap<String, Symbol>,
    pub order: Vec<String>,
}
pub(crate) type RecordRegistry = BTreeMap<String, RecordInfo>;
pub(crate) struct VariantInfo {
    pub symbol: Symbol,
    pub fields: RecordInfo,
}
pub(crate) struct EnumInfo {
    pub variants: BTreeMap<String, VariantInfo>,
    pub order: Vec<String>,
}
pub(crate) type EnumRegistry = BTreeMap<String, EnumInfo>;
pub(crate) struct Interfaces {
    pub modules: BTreeMap<String, ModuleInterface>,
    pub records: RecordRegistry,
    pub enums: EnumRegistry,
}
pub(crate) struct TypeDiagnostic {
    pub path: String,
    pub diagnostic: Diagnostic,
}

pub(crate) fn id(path: &str, at: usize) -> String {
    if path.is_empty() {
        format!("s{at}")
    } else {
        format!("{path}#s{at}")
    }
}
fn symbol(path: &str, name: &Name, kind: SymbolKind, scope: String, ty: Type) -> Symbol {
    Symbol {
        id: id(path, name.span.start),
        name: name.text.clone(),
        kind,
        scope,
        declaration: name.span,
        ty: Some(ty),
        parameters: None,
        type_parameters: Vec::new(),
        mutable: false,
        entry_only: false,
        resource_finalizer: false,
        builtin: None,
    }
}

pub(crate) fn resolve_in(
    ty: &Type,
    local: &ModuleInterface,
    imports: &BTreeMap<String, &ModuleInterface>,
    parameters: &BTreeMap<String, Type>,
) -> Result<Type, Diagnostic> {
    match ty {
        Type::Function {
            parameters: inputs,
            result,
        } => {
            let resolved_inputs = inputs
                .iter()
                .map(|t| resolve_in(t, local, imports, parameters))
                .collect::<Result<Vec<_>, _>>()?;
            let result = Box::new(resolve_in(result, local, imports, parameters)?);
            let ty = Type::Function {
                parameters: resolved_inputs,
                result,
            };
            if contains_resource(&ty) {
                return Err(resource_escape(Span::new(0, 0)));
            }
            Ok(ty)
        }
        Type::List(t) => {
            let element = resolve_in(t, local, imports, parameters)?;
            if contains_resource(&element) {
                return Err(resource_escape(match t.as_ref() {
                    Type::Named { name, .. } => name.span,
                    _ => Span::new(0, 0),
                }));
            }
            Ok(Type::List(Box::new(element)))
        }
        Type::Named {
            name,
            qualifier,
            arguments,
        } => {
            if qualifier.is_none()
                && let Some(parameter) = parameters.get(&name.text)
            {
                if !arguments.is_empty() {
                    return Err(Diagnostic::new(
                        "E0240",
                        "type parameters do not accept arguments",
                        name.span,
                    ));
                }
                return Ok(parameter.clone());
            }
            let module = qualifier
                .as_ref()
                .map_or(Some(local), |q| imports.get(&q.text).copied());
            let found = module
                .and_then(|m| m.get(&name.text))
                .filter(|s| {
                    matches!(
                        s.kind,
                        SymbolKind::Record
                            | SymbolKind::Enum
                            | SymbolKind::Opaque
                            | SymbolKind::Resource
                    )
                })
                .ok_or_else(|| {
                    Diagnostic::new("E0220", format!("unknown declared type '{ty}'"), name.span)
                })?;
            if arguments.len() != found.type_parameters.len() {
                return Err(Diagnostic::new(
                    "E0240",
                    format!(
                        "type '{}' requires {} type arguments; found {}",
                        name.text,
                        found.type_parameters.len(),
                        arguments.len()
                    ),
                    name.span,
                ));
            }
            let arguments = arguments
                .iter()
                .map(|t| resolve_in(t, local, imports, parameters))
                .collect::<Result<Vec<_>, _>>()?;
            if arguments.iter().any(contains_resource) {
                return Err(resource_escape(name.span));
            }
            let mut result = found.ty.clone().expect("nominal type");
            match &mut result {
                Type::Record { arguments: a, .. } | Type::Enum { arguments: a, .. } => {
                    *a = arguments
                }
                Type::Opaque { .. } | Type::Resource { .. } => {}
                _ => unreachable!(),
            }
            Ok(result)
        }
        _ => Ok(ty.clone()),
    }
}
/// Accepted user aggregates cannot contain resources, so this finite check
/// only traverses arguments and the one compiler-owned acquisition envelope.
pub(crate) fn contains_resource(ty: &Type) -> bool {
    match ty {
        Type::Resource { .. } => true,
        Type::List(t) => contains_resource(t),
        Type::Function { parameters, result } => {
            parameters.iter().any(contains_resource) || contains_resource(result)
        }
        Type::Enum { arguments, .. } => {
            crate::stdlib::resource_result(ty) || arguments.iter().any(contains_resource)
        }
        Type::Record { arguments, .. } | Type::Named { arguments, .. } => {
            arguments.iter().any(contains_resource)
        }
        _ => false,
    }
}
pub(crate) fn resource_escape(span: Span) -> Diagnostic {
    Diagnostic::new(
        "E0271",
        "resources cannot escape, be aliased, or be stored in value containers",
        span,
    )
    .help(
        "own the reader with using; pass its binding directly to a non-generic borrowed parameter",
    )
}
pub(crate) fn environment(parameters: &[Type]) -> BTreeMap<String, Type> {
    parameters
        .iter()
        .map(|t| {
            let Type::Parameter { name, .. } = t else {
                unreachable!()
            };
            (name.clone(), t.clone())
        })
        .collect()
}
fn parameters(
    path: &str,
    declaration: &Name,
    names: &[Name],
    reserved: &BTreeSet<&str>,
) -> Result<Vec<Type>, Diagnostic> {
    if names.len() > 32 {
        return Err(Diagnostic::new(
            "E0240",
            "type parameter limit is 32",
            declaration.span,
        ));
    }
    let mut seen = BTreeSet::new();
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            if !seen.insert(&name.text)
                || reserved.contains(name.text.as_str())
                || name.text == declaration.text
            {
                return Err(Diagnostic::new(
                    "E0241",
                    format!(
                        "type parameter '{}' is duplicated or shadows a reserved declaration",
                        name.text
                    ),
                    name.span,
                ));
            }
            Ok(Type::Parameter {
                id: id(path, name.span.start),
                owner: id(path, declaration.span.start),
                index: index as u16,
                name: name.text.clone(),
            })
        })
        .collect()
}
/// Capture-free substitution is bounded independently of source nesting.
pub(crate) fn substitute(
    ty: &Type,
    owner: &str,
    arguments: &[Type],
    span: Span,
) -> Result<Type, Diagnostic> {
    fn walk(
        ty: &Type,
        owner: Option<&str>,
        args: &[Type],
        depth: usize,
        work: &mut usize,
    ) -> Option<Type> {
        *work = work.checked_sub(1)?;
        if depth > 32 {
            return None;
        }
        Some(match ty {
            Type::Parameter {
                owner: found,
                index,
                ..
            } if owner == Some(found.as_str()) => {
                walk(args.get(usize::from(*index))?, None, args, depth, work)?
            }
            Type::List(t) => Type::List(Box::new(walk(t, owner, args, depth + 1, work)?)),
            Type::Function { parameters, result } => Type::Function {
                parameters: parameters
                    .iter()
                    .map(|t| walk(t, owner, args, depth + 1, work))
                    .collect::<Option<Vec<_>>>()?,
                result: Box::new(walk(result, owner, args, depth + 1, work)?),
            },
            Type::Record {
                id,
                name,
                arguments,
            }
            | Type::Enum {
                id,
                name,
                arguments,
            } => {
                let arguments = arguments
                    .iter()
                    .map(|t| walk(t, owner, args, depth + 1, work))
                    .collect::<Option<Vec<_>>>()?;
                if matches!(ty, Type::Record { .. }) {
                    Type::Record {
                        id: id.clone(),
                        name: name.clone(),
                        arguments,
                    }
                } else {
                    Type::Enum {
                        id: id.clone(),
                        name: name.clone(),
                        arguments,
                    }
                }
            }
            _ => ty.clone(),
        })
    }
    let mut budget = crate::analysis::TYPE_NODES;
    walk(ty, Some(owner), arguments, 0, &mut budget).ok_or_else(|| {
        Diagnostic::new(
            "E0243",
            "generic substitution exceeds type depth or work limit",
            span,
        )
    })
}

pub(crate) fn build(
    programs: &BTreeMap<String, &Program>,
    import_paths: &BTreeMap<String, BTreeMap<String, String>>,
) -> Result<Interfaces, TypeDiagnostic> {
    let mut headers = BTreeMap::new();
    for (path, program) in programs {
        let fail = |diagnostic| TypeDiagnostic {
            path: path.clone(),
            diagnostic,
        };
        let reserved: BTreeSet<&str> = program
            .functions
            .iter()
            .map(|f| f.name.text.as_str())
            .chain(program.imports.iter().map(|i| i.alias.text.as_str()))
            .chain(Intrinsic::ALL.iter().map(|i| i.name()))
            .chain(["Int", "Bool", "Text", "Unit", "List", "Fn"])
            .collect();
        let mut records = ModuleInterface::new();
        for (decl, type_parameters, is_enum) in program
            .records
            .iter()
            .map(|r| (&r.name, &r.type_parameters, false))
            .chain(
                program
                    .enums
                    .iter()
                    .map(|e| (&e.name, &e.type_parameters, true)),
            )
        {
            if reserved.contains(decl.text.as_str()) || records.contains_key(&decl.text) {
                return Err(fail(Diagnostic::new(
                    "E0201",
                    format!("name '{}' is already defined or reserved", decl.text),
                    decl.span,
                )));
            }
            let name = if path.is_empty() {
                decl.text.clone()
            } else {
                format!("{path}::{}", decl.text)
            };
            let mut parameter_reserved = reserved.clone();
            parameter_reserved.extend(program.records.iter().map(|r| r.name.text.as_str()));
            parameter_reserved.extend(program.enums.iter().map(|e| e.name.text.as_str()));
            parameter_reserved.extend(program.opaques.iter().map(|o| o.name.text.as_str()));
            parameter_reserved.extend(program.resources.iter().map(|o| o.name.text.as_str()));
            let params =
                parameters(path, decl, type_parameters, &parameter_reserved).map_err(&fail)?;
            let mut entry = symbol(
                path,
                decl,
                if is_enum {
                    SymbolKind::Enum
                } else {
                    SymbolKind::Record
                },
                "module".into(),
                if is_enum {
                    Type::Enum {
                        id: id(path, decl.span.start),
                        name,
                        arguments: params.clone(),
                    }
                } else {
                    Type::Record {
                        id: id(path, decl.span.start),
                        name,
                        arguments: params.clone(),
                    }
                },
            );
            entry.type_parameters = params;
            records.insert(decl.text.clone(), entry);
        }
        for (opaque, resource) in program
            .opaques
            .iter()
            .map(|o| (o, false))
            .chain(program.resources.iter().map(|o| (o, true)))
        {
            if reserved.contains(opaque.name.text.as_str())
                || records.contains_key(&opaque.name.text)
            {
                return Err(fail(Diagnostic::new(
                    "E0201",
                    "opaque name is already defined or reserved",
                    opaque.name.span,
                )));
            }
            let name = if path.is_empty() {
                opaque.name.text.clone()
            } else {
                format!("{path}::{}", opaque.name.text)
            };
            records.insert(
                opaque.name.text.clone(),
                symbol(
                    path,
                    &opaque.name,
                    if resource {
                        SymbolKind::Resource
                    } else {
                        SymbolKind::Opaque
                    },
                    "module".into(),
                    if resource {
                        Type::Resource {
                            id: id(path, opaque.name.span.start),
                            name,
                        }
                    } else {
                        Type::Opaque {
                            id: id(path, opaque.name.span.start),
                            name,
                        }
                    },
                ),
            );
        }
        headers.insert(path.clone(), records);
    }
    let mut modules = BTreeMap::new();
    let mut registry = RecordRegistry::new();
    let mut enums = EnumRegistry::new();
    for (path, program) in programs {
        let fail = |diagnostic| TypeDiagnostic {
            path: path.clone(),
            diagnostic,
        };
        let imports: BTreeMap<_, _> = import_paths
            .get(path)
            .into_iter()
            .flat_map(|m| m.iter())
            .map(|(alias, target)| (alias.clone(), &headers[target]))
            .collect();
        let local = &headers[path];
        for record in &program.records {
            if record.fields.len() > FIELD_LIMIT {
                return Err(fail(Diagnostic::new(
                    "E0226",
                    "record exceeds field limit (1024)",
                    record.name.span,
                )));
            }
            let record_id = id(path, record.name.span.start);
            let params = &local[&record.name.text].type_parameters;
            let env = environment(params);
            let mut fields = BTreeMap::new();
            let mut order = Vec::new();
            for field in &record.fields {
                if fields.contains_key(&field.name.text) {
                    return Err(fail(Diagnostic::new(
                        "E0222",
                        format!("duplicate field '{}'", field.name.text),
                        field.name.span,
                    )));
                }
                let ty = resolve_in(&field.ty, local, &imports, &env).map_err(&fail)?;
                if path != crate::stdlib::FS_KEY && contains_resource(&ty) {
                    return Err(fail(resource_escape(field.name.span)));
                }
                fields.insert(
                    field.name.text.clone(),
                    symbol(path, &field.name, SymbolKind::Field, record_id.clone(), ty),
                );
                order.push(field.name.text.clone());
            }
            registry.insert(record_id, RecordInfo { fields, order });
        }
        for item in &program.enums {
            if item.variants.is_empty() || item.variants.len() > FIELD_LIMIT {
                return Err(fail(Diagnostic::new(
                    "E0231",
                    "enum requires between 1 and 1024 variants",
                    item.name.span,
                )));
            }
            let enum_id = id(path, item.name.span.start);
            let params = &local[&item.name.text].type_parameters;
            let env = environment(params);
            let mut variants = BTreeMap::new();
            let mut order = Vec::new();
            for variant in &item.variants {
                if variants.contains_key(&variant.name.text) {
                    return Err(fail(Diagnostic::new(
                        "E0232",
                        "duplicate enum variant",
                        variant.name.span,
                    )));
                }
                if variant.fields.len() > FIELD_LIMIT {
                    return Err(fail(Diagnostic::new(
                        "E0226",
                        "variant exceeds field limit (1024)",
                        variant.name.span,
                    )));
                }
                let mut fields = BTreeMap::new();
                let mut field_order = Vec::new();
                for field in &variant.fields {
                    if fields.contains_key(&field.name.text) {
                        return Err(fail(Diagnostic::new(
                            "E0222",
                            "duplicate variant field",
                            field.name.span,
                        )));
                    }
                    fields.insert(
                        field.name.text.clone(),
                        symbol(
                            path,
                            &field.name,
                            SymbolKind::Field,
                            id(path, variant.name.span.start),
                            {
                                let ty =
                                    resolve_in(&field.ty, local, &imports, &env).map_err(&fail)?;
                                if path != crate::stdlib::FS_KEY && contains_resource(&ty) {
                                    return Err(fail(resource_escape(field.name.span)));
                                }
                                ty
                            },
                        ),
                    );
                    field_order.push(field.name.text.clone());
                }
                variants.insert(
                    variant.name.text.clone(),
                    VariantInfo {
                        symbol: symbol(
                            path,
                            &variant.name,
                            SymbolKind::Variant,
                            enum_id.clone(),
                            local[&item.name.text].ty.clone().expect("enum type"),
                        ),
                        fields: RecordInfo {
                            fields,
                            order: field_order,
                        },
                    },
                );
                order.push(variant.name.text.clone());
            }
            enums.insert(enum_id, EnumInfo { variants, order });
        }
        let mut exports = local.clone();
        for function in &program.functions {
            if exports.contains_key(&function.name.text)
                || Intrinsic::from_name(&function.name.text).is_some()
                || program
                    .imports
                    .iter()
                    .any(|i| i.alias.text == function.name.text)
            {
                return Err(fail(Diagnostic::new(
                    "E0201",
                    format!("name '{}' is already defined", function.name.text),
                    function.name.span,
                )));
            }
            let reserved: BTreeSet<_> = local
                .keys()
                .map(String::as_str)
                .chain(program.functions.iter().map(|f| f.name.text.as_str()))
                .chain(imports.keys().map(String::as_str))
                .chain(["Int", "Bool", "Text", "Unit", "List", "Fn"])
                .chain(Intrinsic::ALL.iter().map(|i| i.name()))
                .collect();
            let params = parameters(path, &function.name, &function.type_parameters, &reserved)
                .map_err(&fail)?;
            let env = environment(&params);
            let mut function_symbol = symbol(
                path,
                &function.name,
                SymbolKind::Function,
                "module".into(),
                resolve_in(&function.result, local, &imports, &env).map_err(&fail)?,
            );
            if path != crate::stdlib::FS_KEY
                && contains_resource(function_symbol.ty.as_ref().expect("return type"))
            {
                return Err(fail(resource_escape(function.name.span)));
            }
            function_symbol.entry_only = path == crate::stdlib::FS_KEY
                && matches!(function.name.text.as_str(), "read_root" | "create_root");
            function_symbol.resource_finalizer =
                path == crate::stdlib::FS_KEY && function.name.text == "finish";
            function_symbol.type_parameters = params;
            function_symbol.parameters = Some(
                function
                    .params
                    .iter()
                    .map(|p| resolve_in(&p.ty, local, &imports, &env))
                    .collect::<Result<_, _>>()
                    .map_err(&fail)?,
            );
            if path != crate::stdlib::FS_KEY
                && function_symbol
                    .parameters
                    .as_ref()
                    .expect("params")
                    .iter()
                    .any(|t| contains_resource(t) && !matches!(t, Type::Resource { .. }))
            {
                return Err(fail(resource_escape(function.name.span)));
            }
            if !function_symbol.type_parameters.is_empty()
                && function_symbol
                    .parameters
                    .as_ref()
                    .expect("params")
                    .iter()
                    .any(contains_resource)
            {
                return Err(fail(Diagnostic::new(
                    "E0273",
                    "resource borrows require non-generic function signatures",
                    function.name.span,
                )));
            }
            exports.insert(function.name.text.clone(), function_symbol);
        }
        modules.insert(path.clone(), exports);
    }
    Ok(Interfaces {
        modules,
        records: registry,
        enums,
    })
}

/// Compute structural printability as finite parameter requirements. This does
/// not expand recursive applications such as Grow<List<T>> without bound.
pub(crate) fn printable(ty: &Type, records: &RecordRegistry, enums: &EnumRegistry) -> bool {
    #[derive(Clone, Default, PartialEq, Eq)]
    struct Requirement {
        bad: bool,
        parameters: BTreeSet<u16>,
    }
    fn evaluate(
        ty: &Type,
        owner: Option<&str>,
        summaries: &BTreeMap<String, Requirement>,
        work: &mut usize,
    ) -> Option<Requirement> {
        *work = work.checked_sub(1)?;
        let mut result = Requirement::default();
        match ty {
            Type::Unit
            | Type::Opaque { .. }
            | Type::Resource { .. }
            | Type::Named { .. }
            | Type::Function { .. } => result.bad = true,
            Type::Parameter {
                owner: found,
                index,
                ..
            } => {
                if owner == Some(found.as_str()) {
                    result.parameters.insert(*index);
                } else {
                    result.bad = true;
                }
            }
            Type::List(t) => return evaluate(t, owner, summaries, work),
            Type::Record { id, arguments, .. } | Type::Enum { id, arguments, .. } => {
                let summary = summaries.get(id)?;
                result.bad = summary.bad;
                for index in &summary.parameters {
                    let requirement =
                        evaluate(arguments.get(usize::from(*index))?, owner, summaries, work)?;
                    result.bad |= requirement.bad;
                    result.parameters.extend(requirement.parameters);
                }
            }
            _ => {}
        }
        Some(result)
    }
    let mut summaries: BTreeMap<_, _> = records
        .keys()
        .chain(enums.keys())
        .map(|id| (id.clone(), Requirement::default()))
        .collect();
    let mut work = 1_000_000usize;
    loop {
        let mut changed = false;
        for id in records.keys().chain(enums.keys()) {
            let mut next = Requirement::default();
            let fields: Vec<_> = if let Some(record) = records.get(id) {
                record.fields.values().collect()
            } else {
                enums[id]
                    .variants
                    .values()
                    .flat_map(|v| v.fields.fields.values())
                    .collect()
            };
            for field in fields {
                let Some(requirement) = evaluate(
                    field.ty.as_ref().expect("field type"),
                    Some(id),
                    &summaries,
                    &mut work,
                ) else {
                    return false;
                };
                next.bad |= requirement.bad;
                next.parameters.extend(requirement.parameters);
            }
            if summaries[id] != next {
                summaries.insert(id.clone(), next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    evaluate(ty, None, &summaries, &mut work).is_some_and(|r| !r.bad && r.parameters.is_empty())
}

/// Nominal identities can move during a source edit. Compare their mapped IDs,
/// rather than incorrectly requiring equal snapshot offsets or display names.
pub(crate) fn mapped_type(old: &Type, new: &Type, ids: &BTreeMap<String, String>) -> bool {
    match (old, new) {
        (Type::List(a), Type::List(b)) => mapped_type(a, b, ids),
        (
            Type::Function {
                parameters: a,
                result: ar,
            },
            Type::Function {
                parameters: b,
                result: br,
            },
        ) => mapped_types(a, b, ids) && mapped_type(ar, br, ids),
        (
            Type::Record {
                id: a,
                arguments: x,
                ..
            },
            Type::Record {
                id: b,
                arguments: y,
                ..
            },
        )
        | (
            Type::Enum {
                id: a,
                arguments: x,
                ..
            },
            Type::Enum {
                id: b,
                arguments: y,
                ..
            },
        ) => ids.get(a) == Some(b) && mapped_types(x, y, ids),
        (
            Type::Parameter {
                id: a,
                owner: ao,
                index: ai,
                ..
            },
            Type::Parameter {
                id: b,
                owner: bo,
                index: bi,
                ..
            },
        ) => ids.get(a) == Some(b) && ids.get(ao) == Some(bo) && ai == bi,
        (Type::Opaque { id: a, .. }, Type::Opaque { id: b, .. })
        | (Type::Resource { id: a, .. }, Type::Resource { id: b, .. }) => ids.get(a) == Some(b),
        (Type::Named { .. }, _) | (_, Type::Named { .. }) => false,
        _ => old == new,
    }
}

fn mapped_types(a: &[Type], b: &[Type], ids: &BTreeMap<String, String>) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| mapped_type(x, y, ids))
}
pub(crate) fn mapped_symbol(old: &Symbol, new: &Symbol, ids: &BTreeMap<String, String>) -> bool {
    mapped_types(&old.type_parameters, &new.type_parameters, ids)
        && old.entry_only == new.entry_only
        && old.resource_finalizer == new.resource_finalizer
        && old.kind == new.kind
        && old.mutable == new.mutable
        && match (&old.ty, &new.ty) {
            (Some(a), Some(b)) => mapped_type(a, b, ids),
            (None, None) => true,
            _ => false,
        }
        && match (&old.parameters, &new.parameters) {
            (Some(a), Some(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| mapped_type(a, b, ids))
            }
            (None, None) => true,
            _ => false,
        }
}

pub(crate) fn mapped_records(
    old: &[crate::semantic::RecordDescriptor],
    new: &[crate::semantic::RecordDescriptor],
    ids: &BTreeMap<String, String>,
) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let new: BTreeMap<_, _> = new.iter().map(|r| (&r.symbol_id, &r.fields)).collect();
    old.iter().all(|r| {
        let Some(id) = ids.get(&r.symbol_id) else {
            return false;
        };
        let Some(fields) = new.get(id) else {
            return false;
        };
        r.fields.len() == fields.len()
            && r.fields
                .iter()
                .zip(fields.iter())
                .all(|(a, b)| ids.get(a) == Some(b))
    })
}

pub(crate) fn unknown_field(name: &Name) -> Diagnostic {
    Diagnostic::new(
        "E0221",
        format!("unknown record field '{}'", name.text),
        name.span,
    )
}

pub(crate) fn mapped_enums(
    old: &[crate::semantic::EnumDescriptor],
    new: &[crate::semantic::EnumDescriptor],
    ids: &BTreeMap<String, String>,
) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let new: BTreeMap<_, _> = new.iter().map(|e| (&e.symbol_id, &e.variants)).collect();
    old.iter().all(|e| {
        let Some(id) = ids.get(&e.symbol_id) else {
            return false;
        };
        let Some(variants) = new.get(id) else {
            return false;
        };
        e.variants.len() == variants.len()
            && e.variants.iter().zip(variants.iter()).all(|(a, b)| {
                ids.get(&a.symbol_id) == Some(&b.symbol_id)
                    && a.fields.len() == b.fields.len()
                    && a.fields
                        .iter()
                        .zip(&b.fields)
                        .all(|(a, b)| ids.get(a) == Some(b))
            })
    })
}
pub(crate) fn not_record(span: Span) -> Diagnostic {
    Diagnostic::new("E0225", "field access requires a record value", span)
}

/// A checked edit must retain both arms and the exact error/return contract.
pub(crate) fn mapped_propagations(
    old: &[crate::semantic::Propagation],
    new: &[crate::semantic::Propagation],
    ids: &BTreeMap<String, String>,
    offset: impl Fn(usize) -> usize,
) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let updated: BTreeMap<_, _> = new.iter().map(|p| (p.operator.start, p)).collect();
    old.iter().all(|p| {
        let Some(n) = updated.get(&offset(p.operator.start)) else {
            return false;
        };
        offset(p.operator.end) == n.operator.end
            && offset(p.operand.start) == n.operand.start
            && offset(p.operand.end) == n.operand.end
            && ids.get(&p.function) == Some(&n.function)
            && ids.get(&p.success_variant) == Some(&n.success_variant)
            && ids.get(&p.success_field) == Some(&n.success_field)
            && ids.get(&p.error_variant) == Some(&n.error_variant)
            && ids.get(&p.error_field) == Some(&n.error_field)
            && mapped_type(&p.result_type, &n.result_type, ids)
            && mapped_type(&p.return_type, &n.return_type, ids)
            && mapped_type(&p.value_type, &n.value_type, ids)
            && mapped_type(&p.error_type, &n.error_type, ids)
    })
}

/// Rename preserves the implicit lifetime owner, both branches and binding IDs.
pub(crate) fn mapped_resources(
    old: &[crate::semantic::ResourceScope],
    new: &[crate::semantic::ResourceScope],
    ids: &BTreeMap<String, String>,
    offset: impl Fn(usize) -> usize,
) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let updated: BTreeMap<_, _> = new.iter().map(|r| (r.keyword.start, r)).collect();
    old.iter().all(|r| {
        let Some(n) = updated.get(&offset(r.keyword.start)) else {
            return false;
        };
        let spans = [
            (r.keyword, n.keyword),
            (r.initializer, n.initializer),
            (r.body, n.body),
            (r.else_body, n.else_body),
        ];
        spans
            .iter()
            .all(|(a, b)| offset(a.start) == b.start && offset(a.end) == b.end)
            && (if r.owner == "module" || r.owner.ends_with("#module") {
                r.owner == n.owner
            } else {
                ids.get(&r.owner) == Some(&n.owner)
            })
            && ids.get(&r.binding) == Some(&n.binding)
            && match (&r.error_binding, &n.error_binding) {
                (None, None) => true,
                (Some(a), Some(b)) => ids.get(a) == Some(b),
                _ => false,
            }
            && r.release == n.release
            && r.protocol == n.protocol
            && r.finalization == n.finalization
            && mapped_type(&r.resource_type, &n.resource_type, ids)
            && mapped_type(&r.open_type, &n.open_type, ids)
            && mapped_type(&r.error_type, &n.error_type, ids)
    })
}

pub(crate) fn mapped_closures(
    old: &[crate::semantic::ClosureDescriptor],
    new: &[crate::semantic::ClosureDescriptor],
    ids: &BTreeMap<String, String>,
    offset: impl Fn(usize) -> usize,
) -> bool {
    if old.len() != new.len() {
        return false;
    }
    let updated: BTreeMap<_, _> = new.iter().map(|c| (c.keyword.start, c)).collect();
    old.iter().all(|c| {
        let Some(n) = updated.get(&offset(c.keyword.start)) else {
            return false;
        };
        ids.get(&c.symbol_id) == Some(&n.symbol_id)
            && (if c.creator == "module" || c.creator.ends_with("#module") {
                c.creator == n.creator
            } else {
                ids.get(&c.creator) == Some(&n.creator)
            })
            && offset(c.keyword.end) == n.keyword.end
            && offset(c.body.start) == n.body.start
            && offset(c.body.end) == n.body.end
            && c.captures.len() == n.captures.len()
            && c.captures.iter().zip(&n.captures).all(|(a, b)| {
                ids.get(&a.symbol_id) == Some(&b.symbol_id)
                    && offset(a.span.start) == b.span.start
                    && offset(a.span.end) == b.span.end
                    && a.mode == b.mode
                    && mapped_type(&a.ty, &b.ty, ids)
            })
    })
}
