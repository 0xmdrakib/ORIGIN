//! Compiler admission/metadata work limits; not an OS memory sandbox.
use crate::diagnostic::Span;
use crate::{diagnostic::Diagnostic, syntax::*, types::TypeDiagnostic};
use serde::Serialize;
use std::{
    cell::Cell,
    collections::BTreeMap,
    io::{self, Write},
};
pub const IDENTIFIER_BYTES: usize = 256;
pub const TOKEN_LIMIT: usize = 262_144;
pub const MODULE_PATH_BYTES: usize = 1024;
pub const MODULE_COMPONENT_BYTES: usize = 255;
pub const MODULE_COMPONENTS: usize = 64;
pub const URI_BYTES: usize = 327_680;
pub const DOCUMENT_LOCATOR_BYTES: usize = 4 * 1_048_576;
pub const TYPE_NODES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Limits {
    pub identity_units: u64,
    pub type_bytes: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            identity_units: 32 * 1_048_576,
            type_bytes: 32 * 1_048_576,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Report {
    pub limits: Limits,
    pub identity_units: u64,
    pub type_bytes: u64,
}
#[derive(Debug)]
pub(crate) struct Budget {
    limits: Limits,
    identity_units: u64,
    remaining: Cell<u64>,
}
impl Budget {
    pub fn report(&self) -> Report {
        Report {
            limits: self.limits,
            identity_units: self.identity_units,
            type_bytes: self.limits.type_bytes - self.remaining.get(),
        }
    }
    pub fn charge_type(&self, ty: &Type, span: Span) -> Result<(), Diagnostic> {
        validate_types(std::iter::once(ty), span)?;
        struct Counter {
            remaining: u64,
        }
        impl Write for Counter {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.remaining = self
                    .remaining
                    .checked_sub(data.len() as u64)
                    .ok_or_else(|| io::Error::other("type metadata budget exceeded"))?;
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut counter = Counter {
            remaining: self.remaining.get(),
        };
        let result = serde_json::to_writer(&mut counter, ty);
        self.remaining.set(counter.remaining);
        result.map_err(|_| {
            limit_error(
                span,
                format!(
                    "analysis type-byte budget exceeded ({})",
                    self.limits.type_bytes
                ),
            )
        })
    }
}
pub(crate) fn validate_types<'a>(
    types: impl IntoIterator<Item = &'a Type>,
    span: Span,
) -> Result<(), Diagnostic> {
    let mut pending: Vec<_> = types.into_iter().map(|ty| (ty, 0)).collect();
    let mut nodes = 0;
    while let Some((ty, depth)) = pending.pop() {
        nodes += 1;
        if nodes > TYPE_NODES || depth > 32 {
            return Err(limit_error(
                span,
                "compound type/signature exceeds 4096 nodes or depth 32",
            ));
        }
        match ty {
            Type::List(value) => pending.push((value, depth + 1)),
            Type::Function { parameters, result } => {
                pending.push((result, depth + 1));
                pending.extend(parameters.iter().map(|t| (t, depth + 1)));
            }
            Type::Named { arguments, .. }
            | Type::Record { arguments, .. }
            | Type::Enum { arguments, .. } => {
                pending.extend(arguments.iter().map(|t| (t, depth + 1)))
            }
            _ => {}
        }
    }
    Ok(())
}
enum Item<'a> {
    Name(&'a Name),
    Type(&'a Type),
    Expr(&'a Expr),
    Stmt(&'a Stmt),
    Block(&'a Block),
}
pub(crate) fn prepare(
    programs: &BTreeMap<String, &Program>,
    limits: Limits,
) -> Result<Budget, TypeDiagnostic> {
    let mut total = 0u64;
    let mut widest = 32usize;
    let mut counts = Vec::new();
    for (path, program) in programs {
        let fail = |diagnostic| TypeDiagnostic {
            path: path.clone(),
            diagnostic,
        };
        let mut pending = Vec::new();
        let mut nodes = 1u64;
        let mut longest = 0usize;
        for import in &program.imports {
            nodes += 1;
            pending.push(Item::Name(&import.alias));
        }
        for declaration in program.opaques.iter().chain(&program.resources) {
            nodes += 1;
            pending.push(Item::Name(&declaration.name));
        }
        for record in &program.records {
            nodes += 1;
            pending.push(Item::Name(&record.name));
            pending.extend(record.type_parameters.iter().map(Item::Name));
            for field in &record.fields {
                nodes += 1;
                validate_types([&field.ty], field.name.span).map_err(&fail)?;
                pending.push(Item::Name(&field.name));
                pending.push(Item::Type(&field.ty));
            }
        }
        for enumeration in &program.enums {
            nodes += 1;
            pending.push(Item::Name(&enumeration.name));
            pending.extend(enumeration.type_parameters.iter().map(Item::Name));
            for variant in &enumeration.variants {
                nodes += 1;
                pending.push(Item::Name(&variant.name));
                for field in &variant.fields {
                    nodes += 1;
                    validate_types([&field.ty], field.name.span).map_err(&fail)?;
                    pending.push(Item::Name(&field.name));
                    pending.push(Item::Type(&field.ty));
                }
            }
        }
        for function in &program.functions {
            nodes += 1;
            validate_types(
                function
                    .params
                    .iter()
                    .map(|p| &p.ty)
                    .chain([&function.result]),
                function.name.span,
            )
            .map_err(&fail)?;
            pending.push(Item::Name(&function.name));
            pending.extend(function.type_parameters.iter().map(Item::Name));
            pending.push(Item::Type(&function.result));
            pending.push(Item::Block(&function.body));
            for param in &function.params {
                nodes += 1;
                pending.push(Item::Name(&param.name));
                pending.push(Item::Type(&param.ty));
            }
        }
        pending.extend(program.statements.iter().map(Item::Stmt));
        while let Some(item) = pending.pop() {
            nodes += 1;
            match item {
                Item::Name(name) => {
                    if name.text.len() > IDENTIFIER_BYTES {
                        return Err(fail(limit_error(
                            name.span,
                            "AST identifier exceeds 256 bytes",
                        )));
                    }
                    longest = longest.max(name.text.len());
                }
                Item::Type(ty) => match ty {
                    Type::List(t) => pending.push(Item::Type(t)),
                    Type::Function { parameters, result } => {
                        pending.extend(parameters.iter().map(Item::Type));
                        pending.push(Item::Type(result));
                    }
                    Type::Named {
                        name,
                        qualifier,
                        arguments,
                    } => {
                        pending.push(Item::Name(name));
                        if let Some(q) = qualifier {
                            pending.push(Item::Name(q));
                        }
                        pending.extend(arguments.iter().map(Item::Type));
                    }
                    Type::Record { arguments, .. } | Type::Enum { arguments, .. } => {
                        pending.extend(arguments.iter().map(Item::Type))
                    }
                    _ => {}
                },
                Item::Block(block) => pending.extend(block.statements.iter().map(Item::Stmt)),
                Item::Stmt(stmt) => match &stmt.kind {
                    StmtKind::Using { data } => {
                        pending.extend([
                            Item::Name(&data.name),
                            Item::Expr(&data.value),
                            Item::Block(&data.body),
                            Item::Name(&data.error),
                            Item::Block(&data.else_body),
                        ]);
                    }
                    StmtKind::Binding {
                        name,
                        annotation,
                        value,
                        ..
                    } => {
                        pending.push(Item::Name(name));
                        if let Some(ty) = annotation {
                            validate_types([ty], name.span).map_err(&fail)?;
                            pending.push(Item::Type(ty));
                        }
                        pending.push(Item::Expr(value));
                    }
                    StmtKind::Assign { name, path, value } => {
                        pending.push(Item::Name(name));
                        pending.push(Item::Expr(value));
                        for p in path {
                            nodes += 1;
                            match p {
                                Projection::Field { name } => pending.push(Item::Name(name)),
                                Projection::Index { index } => pending.push(Item::Expr(index)),
                            }
                        }
                    }
                    StmtKind::Block { body } => pending.push(Item::Block(body)),
                    StmtKind::If {
                        condition,
                        then_branch,
                        else_branch,
                    } => {
                        pending.push(Item::Expr(condition));
                        pending.push(Item::Block(then_branch));
                        if let Some(s) = else_branch {
                            pending.push(Item::Stmt(s));
                        }
                    }
                    StmtKind::While { condition, body } => {
                        pending.push(Item::Expr(condition));
                        pending.push(Item::Block(body));
                    }
                    StmtKind::For {
                        name,
                        collection,
                        body,
                    } => {
                        pending.extend([
                            Item::Name(name),
                            Item::Expr(collection),
                            Item::Block(body),
                        ]);
                    }
                    StmtKind::Match { value, arms } => {
                        pending.push(Item::Expr(value));
                        for arm in arms {
                            nodes += 1;
                            pending.push(Item::Name(&arm.pattern.enum_name));
                            pending.push(Item::Name(&arm.pattern.variant));
                            if let Some(q) = &arm.pattern.qualifier {
                                pending.push(Item::Name(q));
                            }
                            for field in &arm.pattern.fields {
                                nodes += 1;
                                pending
                                    .extend([Item::Name(&field.name), Item::Name(&field.binding)]);
                            }
                            pending.push(Item::Block(&arm.body));
                        }
                    }
                    StmtKind::Return { value: Some(value) } | StmtKind::Expression { value } => {
                        pending.push(Item::Expr(value))
                    }
                    _ => {}
                },
                Item::Expr(expr) => match &expr.kind {
                    ExprKind::Name { name } => pending.push(Item::Name(name)),
                    ExprKind::List { elements } => pending.extend(elements.iter().map(Item::Expr)),
                    ExprKind::Index { collection, index } => {
                        pending.extend([Item::Expr(collection), Item::Expr(index)])
                    }
                    ExprKind::Field { record, name } => {
                        pending.extend([Item::Expr(record), Item::Name(name)])
                    }
                    ExprKind::Propagate { operand, .. } | ExprKind::Unary { operand, .. } => {
                        pending.push(Item::Expr(operand))
                    }
                    ExprKind::Binary { left, right, .. } => {
                        pending.extend([Item::Expr(left), Item::Expr(right)])
                    }
                    ExprKind::FunctionReference {
                        callee,
                        qualifier,
                        type_arguments,
                    }
                    | ExprKind::Call {
                        callee,
                        qualifier,
                        type_arguments,
                        ..
                    }
                    | ExprKind::Construct {
                        callee,
                        qualifier,
                        type_arguments,
                        ..
                    } => {
                        validate_types(type_arguments, expr.span).map_err(&fail)?;
                        pending.push(Item::Name(callee));
                        if let Some(q) = qualifier {
                            pending.push(Item::Name(q));
                        }
                        pending.extend(type_arguments.iter().map(Item::Type));
                        match &expr.kind {
                            ExprKind::Call { arguments, .. } => {
                                pending.extend(arguments.iter().map(Item::Expr))
                            }
                            ExprKind::Construct { fields, .. } => {
                                for f in fields {
                                    nodes += 1;
                                    pending.extend([Item::Name(&f.name), Item::Expr(&f.value)]);
                                }
                            }
                            _ => {}
                        }
                    }
                    ExprKind::Variant {
                        enum_name,
                        qualifier,
                        type_arguments,
                        variant,
                        fields,
                    } => {
                        validate_types(type_arguments, expr.span).map_err(&fail)?;
                        pending.extend([Item::Name(enum_name), Item::Name(variant)]);
                        if let Some(q) = qualifier {
                            pending.push(Item::Name(q));
                        }
                        pending.extend(type_arguments.iter().map(Item::Type));
                        for f in fields {
                            nodes += 1;
                            pending.extend([Item::Name(&f.name), Item::Expr(&f.value)]);
                        }
                    }
                    ExprKind::Closure { data } => {
                        validate_types(
                            data.params.iter().map(|p| &p.ty).chain([&data.result]),
                            data.keyword,
                        )
                        .map_err(&fail)?;
                        pending.extend(data.captures.iter().map(Item::Name));
                        pending.push(Item::Type(&data.result));
                        for p in &data.params {
                            nodes += 1;
                            pending.extend([Item::Name(&p.name), Item::Type(&p.ty)]);
                        }
                        pending.push(Item::Block(&data.body));
                    }
                    _ => {}
                },
            }
        }
        widest = widest.max(path.len() + longest + 32);
        counts.push((path.clone(), program.span, nodes));
    }
    for (path, span, nodes) in counts {
        total = total.saturating_add(nodes.saturating_mul(widest as u64));
        if total > limits.identity_units {
            return Err(TypeDiagnostic {
                path,
                diagnostic: limit_error(
                    span,
                    format!(
                        "analysis identity-work budget exceeded ({})",
                        limits.identity_units
                    ),
                ),
            });
        }
    }
    Ok(Budget {
        limits,
        identity_units: total,
        remaining: Cell::new(limits.type_bytes),
    })
}

pub(crate) fn component(value: &str) -> bool {
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.len() > MODULE_COMPONENT_BYTES
        || value.ends_with('.')
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
    {
        return false;
    }
    let stem = value.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}
pub(crate) fn module_path(value: &str) -> Result<(), &'static str> {
    if value.len() > MODULE_PATH_BYTES {
        return Err("module path exceeds limit (1024 bytes)");
    }
    if !value.ends_with(".origin")
        || value.split('/').count() > MODULE_COMPONENTS
        || !value.split('/').all(component)
    {
        return Err(
            "module path needs at most 64 portable components of at most 255 bytes and the .origin extension",
        );
    }
    Ok(())
}
pub(crate) fn label(value: &str) -> String {
    if value.len() <= MODULE_PATH_BYTES {
        return value.into();
    }
    let mut end = MODULE_PATH_BYTES - 3;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &value[..end])
}
pub(crate) fn source_prefix(value: &str) -> &str {
    let mut end = value.len().min(1_048_576);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}
pub(crate) fn limit_error(span: Span, message: impl Into<String>) -> crate::diagnostic::Diagnostic {
    crate::diagnostic::Diagnostic::new("E0296", message, span)
}
