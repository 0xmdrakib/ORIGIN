use crate::builtins::{BuiltinContract, Intrinsic, TypeRule};
use crate::diagnostic::{Diagnostic, Span};
use crate::syntax::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[path = "semantic_closures.rs"]
mod closures;
#[path = "semantic_lists.rs"]
mod lists;

pub use crate::protocol::SEMANTIC_SCHEMA;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolKind {
    Function,
    Closure,
    TypeParameter,
    Parameter,
    Variable,
    LoopBinding,
    Builtin,
    Record,
    Field,
    Enum,
    Opaque,
    Resource,
    ResourceBinding,
    Variant,
    PatternBinding,
}

#[derive(Debug, Clone, Serialize)]
pub struct Symbol {
    pub id: String,
    pub name: String,
    pub kind: SymbolKind,
    pub scope: String,
    pub declaration: Span,
    /// Value type, or return type for functions.
    pub ty: Option<Type>,
    pub parameters: Option<Vec<Type>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub type_parameters: Vec<Type>,
    pub mutable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub entry_only: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resource_finalizer: bool,
    pub builtin: Option<BuiltinContract>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Scope {
    pub id: String,
    pub parent: Option<String>,
    pub owner: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct Reference {
    pub span: Span,
    pub symbol_id: String,
    pub owner: String,
    pub scope: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TypedExpression {
    pub span: Span,
    pub ty: Type,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Dependency {
    pub from: String,
    pub to: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SemanticModel {
    pub schema_version: String,
    pub scopes: Vec<Scope>,
    pub symbols: Vec<Symbol>,
    pub references: Vec<Reference>,
    pub expressions: Vec<TypedExpression>,
    pub dependencies: Vec<Dependency>,
    pub records: Vec<RecordDescriptor>,
    pub enums: Vec<EnumDescriptor>,
    pub propagations: Vec<Propagation>,
    pub resource_scopes: Vec<ResourceScope>,
    pub closures: Vec<ClosureDescriptor>,
    #[serde(skip)]
    pub(crate) instantiations: Vec<Instantiation>,
}

/// Checked lowering seeds, not additional public semantic wire fields.
#[derive(Debug, Clone)]
pub struct Instantiation {
    pub span: Span,
    pub target: String,
    pub arguments: Vec<Type>,
    pub function_value: bool,
}
impl SemanticModel {
    pub fn instantiations(&self) -> &[Instantiation] {
        &self.instantiations
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ClosureDescriptor {
    pub symbol_id: String,
    pub creator: String,
    pub keyword: Span,
    pub body: Span,
    pub captures: Vec<Capture>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Capture {
    pub symbol_id: String,
    pub span: Span,
    pub ty: Type,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResourceScope {
    pub keyword: Span,
    pub initializer: Span,
    pub body: Span,
    pub else_body: Span,
    pub owner: String,
    pub binding: String,
    pub error_binding: Option<String>,
    pub resource_type: Type,
    pub open_type: Type,
    pub error_type: Type,
    pub release: String,
    pub protocol: crate::stdlib::ResourceProtocol,
    pub finalization: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Propagation {
    pub operator: Span,
    pub operand: Span,
    pub function: String,
    pub result_type: Type,
    pub return_type: Type,
    pub value_type: Type,
    pub error_type: Type,
    pub success_variant: String,
    pub success_field: String,
    pub error_variant: String,
    pub error_field: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnumDescriptor {
    pub symbol_id: String,
    pub variants: Vec<VariantDescriptor>,
}
#[derive(Debug, Clone, Serialize)]
pub struct VariantDescriptor {
    pub symbol_id: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordDescriptor {
    pub symbol_id: String,
    pub fields: Vec<String>,
}
pub(crate) type ModuleInterface = BTreeMap<String, Symbol>;

pub fn analyze(program: &Program) -> Result<SemanticModel, Diagnostic> {
    analyze_with_limits(program, crate::analysis::Limits::default()).map(|(model, _)| model)
}
pub fn analyze_with_limits(
    program: &Program,
    limits: crate::analysis::Limits,
) -> Result<(SemanticModel, crate::analysis::Report), Diagnostic> {
    if let Some(import) = program.imports.first() {
        return Err(
            Diagnostic::new("E0500", "imports require project compilation", import.span)
                .help("use origin project-check, project-run, project-inspect or project-effects"),
        );
    }
    let programs = BTreeMap::from([(String::new(), program)]);
    let budget = crate::analysis::prepare(&programs, limits).map_err(|e| e.diagnostic)?;
    let interfaces = crate::types::build(&programs, &BTreeMap::new()).map_err(|e| e.diagnostic)?;
    let catalog = crate::generics::Catalog::new(
        interfaces
            .modules
            .values()
            .flat_map(|m| m.values())
            .cloned(),
    );
    let model = analyze_module(
        program,
        "",
        &interfaces.modules[""],
        &BTreeMap::new(),
        &interfaces.records,
        &interfaces.enums,
        AnalysisContext {
            catalog: &catalog,
            budget: &budget,
        },
    )?;
    Ok((model, budget.report()))
}

pub(crate) struct AnalysisContext<'a> {
    pub catalog: &'a crate::generics::Catalog,
    pub budget: &'a crate::analysis::Budget,
}

/// Imported signatures are lookup entries, not declarations in this source file.
pub(crate) fn analyze_module(
    program: &Program,
    path: &str,
    local: &ModuleInterface,
    imports: &BTreeMap<String, &ModuleInterface>,
    records: &crate::types::RecordRegistry,
    enums: &crate::types::EnumRegistry,
    context: AnalysisContext<'_>,
) -> Result<SemanticModel, Diagnostic> {
    let AnalysisContext { catalog, budget } = context;
    let mut checker = Checker {
        model: SemanticModel {
            schema_version: SEMANTIC_SCHEMA.into(),
            scopes: vec![
                Scope {
                    id: "prelude".into(),
                    parent: None,
                    owner: "prelude".into(),
                    span: Span::new(0, 0),
                },
                Scope {
                    id: "module".into(),
                    parent: Some("prelude".into()),
                    owner: "module".into(),
                    span: program.span,
                },
                Scope {
                    id: "script".into(),
                    parent: Some("module".into()),
                    owner: "module".into(),
                    span: program.span,
                },
            ],
            symbols: Vec::new(),
            references: Vec::new(),
            expressions: Vec::new(),
            dependencies: Vec::new(),
            records: Vec::new(),
            enums: Vec::new(),
            propagations: Vec::new(),
            resource_scopes: Vec::new(),
            closures: Vec::new(),
            instantiations: Vec::new(),
        },
        functions: BTreeMap::new(),
        reserved: imports.keys().cloned().collect(),
        imports,
        imported_ids: BTreeSet::new(),
        local,
        records,
        enums,
        path,
        type_environment: BTreeMap::new(),
        return_type: None,
        propagation_context: None,
        resource_initializer: None,
        callback_argument: None,
        captured: BTreeSet::new(),
        closure_depth: 0,
        hint_depth: std::cell::Cell::new(0),
        hint_applications: std::cell::Cell::new(0),
        application_depth: std::rc::Rc::new(std::cell::Cell::new(0)),
        generics: catalog,
        budget,
    };
    for intrinsic in Intrinsic::ALL {
        if intrinsic
            .private_module()
            .is_some_and(|module| path != module)
        {
            continue;
        }
        let contract = intrinsic.contract();
        let ty = if let TypeRule::Exact(ty) = &contract.result {
            Some(ty.clone())
        } else {
            None
        };
        let parameters = contract
            .parameters
            .iter()
            .map(|p| {
                if let TypeRule::Exact(ty) = p {
                    Some(ty.clone())
                } else {
                    None
                }
            })
            .collect();
        checker
            .functions
            .insert(intrinsic.name().into(), checker.model.symbols.len());
        checker.push_symbol(Symbol {
            id: format!("builtin:{}", intrinsic.name()),
            name: intrinsic.name().into(),
            kind: SymbolKind::Builtin,
            scope: "prelude".into(),
            declaration: Span::new(0, 0),
            ty,
            parameters,
            type_parameters: Vec::new(),
            mutable: false,
            entry_only: false,
            resource_finalizer: false,
            builtin: Some(contract),
        })?;
    }
    for opaque in program.opaques.iter().chain(&program.resources) {
        let symbol = local[&opaque.name.text].clone();
        checker
            .functions
            .insert(opaque.name.text.clone(), checker.model.symbols.len());
        checker.push_symbol(symbol)?;
    }
    for record in &program.records {
        let symbol = local[&record.name.text].clone();
        let id = symbol.id.clone();
        checker
            .functions
            .insert(record.name.text.clone(), checker.model.symbols.len());
        checker.push_symbol(symbol)?;
        checker.model.scopes.push(Scope {
            id: id.clone(),
            parent: Some("module".into()),
            owner: id.clone(),
            span: record.span,
        });
        let info = &records[&id];
        checker.model.records.push(RecordDescriptor {
            symbol_id: id.clone(),
            fields: info
                .order
                .iter()
                .map(|name| info.fields[name].id.clone())
                .collect(),
        });
        for field in &info.order {
            checker.push_symbol(info.fields[field].clone())?;
        }
    }
    for function in &program.functions {
        let index = checker.declare(
            &function.name,
            SymbolKind::Function,
            "module",
            local[&function.name.text]
                .ty
                .clone()
                .expect("function result"),
            &Bindings::new("module"),
        )?;
        checker.model.symbols[index].entry_only = local[&function.name.text].entry_only;
        checker.model.symbols[index].resource_finalizer =
            local[&function.name.text].resource_finalizer;
        for ty in local[&function.name.text].parameters.iter().flatten() {
            budget.charge_type(ty, function.name.span)?;
        }
        checker.model.symbols[index].parameters = local[&function.name.text].parameters.clone();
        for ty in &local[&function.name.text].type_parameters {
            budget.charge_type(ty, function.name.span)?;
        }
        checker.model.symbols[index].type_parameters =
            local[&function.name.text].type_parameters.clone();
        checker.functions.insert(function.name.text.clone(), index);
    }
    for item in &program.enums {
        let symbol = local[&item.name.text].clone();
        let id = symbol.id.clone();
        checker
            .functions
            .insert(item.name.text.clone(), checker.model.symbols.len());
        checker.push_symbol(symbol)?;
        checker.model.scopes.push(Scope {
            id: id.clone(),
            parent: Some("module".into()),
            owner: id.clone(),
            span: item.span,
        });
        let info = &enums[&id];
        let mut variants = Vec::new();
        for variant in &item.variants {
            let entry = &info.variants[&variant.name.text];
            let variant_id = entry.symbol.id.clone();
            checker.push_symbol(entry.symbol.clone())?;
            checker.model.scopes.push(Scope {
                id: variant_id.clone(),
                parent: Some(id.clone()),
                owner: variant_id.clone(),
                span: variant.span,
            });
            for field in &entry.fields.order {
                checker.push_symbol(entry.fields.fields[field].clone())?;
            }
            variants.push(VariantDescriptor {
                symbol_id: variant_id,
                fields: entry
                    .fields
                    .order
                    .iter()
                    .map(|name| entry.fields.fields[name].id.clone())
                    .collect(),
            });
        }
        checker.model.enums.push(EnumDescriptor {
            symbol_id: id,
            variants,
        });
    }
    for record in &program.records {
        let owner = crate::types::id(path, record.name.span.start);
        checker.type_parameters(
            &record.type_parameters,
            &local[&record.name.text].type_parameters,
            &owner,
        )?;
        let locals = Bindings::new(&owner);
        for field in &record.fields {
            checker.annotation(&field.ty, &locals, &owner)?;
        }
    }
    for item in &program.enums {
        let owner = crate::types::id(path, item.name.span.start);
        checker.type_parameters(
            &item.type_parameters,
            &local[&item.name.text].type_parameters,
            &owner,
        )?;
        for variant in &item.variants {
            let owner = crate::types::id(path, variant.name.span.start);
            let locals = Bindings::new(&owner);
            for field in &variant.fields {
                checker.annotation(&field.ty, &locals, &owner)?;
            }
        }
    }
    for function in &program.functions {
        let owner = checker.model.symbols[checker.functions[&function.name.text]]
            .id
            .clone();
        checker.model.scopes.push(Scope {
            id: owner.clone(),
            parent: Some("module".into()),
            owner: owner.clone(),
            span: function.span,
        });
        checker.type_parameters(
            &function.type_parameters,
            &local[&function.name.text].type_parameters,
            &owner,
        )?;
        let mut locals = Bindings::new(&owner);
        let result = checker.annotation(&function.result, &locals, &owner)?;
        for param in &function.params {
            let ty = checker.annotation(&param.ty, &locals, &owner)?;
            let index = checker.declare(&param.name, SymbolKind::Parameter, &owner, ty, &locals)?;
            locals.insert(param.name.text.clone(), index);
        }
        checker.return_type = Some(result.clone());
        let returned = checker.statements(
            &function.body.statements,
            &mut locals,
            &owner,
            Some(result.clone()),
            0,
        )?;
        if returned.falls_through() && result != Type::Unit {
            return Err(Diagnostic::new(
                "E0202",
                format!(
                    "function '{}' must return {}",
                    function.name.text, result
                ),
                function.name.span,
            )
            .help("return a value on every possible fallthrough path; loops are analyzed conservatively"));
        }
    }
    checker.type_environment.clear();
    checker.return_type = None;
    checker.statements(
        &program.statements,
        &mut Bindings::new("script"),
        "module",
        None,
        0,
    )?;
    checker
        .model
        .symbols
        .retain(|s| !checker.imported_ids.contains(&s.id));
    checker
        .model
        .scopes
        .sort_by_key(|s| (s.span.start, s.id.clone()));
    checker
        .model
        .symbols
        .sort_by_key(|s| (s.declaration.start, s.id.clone()));
    checker.model.references.sort_by_key(|r| r.span.start);
    checker.model.propagations.sort_by_key(|p| p.operator.start);
    checker.model.closures.sort_by_key(|p| p.keyword.start);
    checker
        .model
        .instantiations
        .sort_by_key(|p| (p.span.start, p.span.end));
    checker
        .model
        .resource_scopes
        .sort_by_key(|p| p.keyword.start);
    checker
        .model
        .expressions
        .sort_by_key(|e| (e.span.start, e.span.end));
    checker.model.dependencies.sort();
    checker.model.dependencies.dedup();
    Ok(checker.model)
}

struct Bindings {
    frames: Vec<(String, BTreeMap<String, usize>)>,
}
impl Bindings {
    fn new(scope: &str) -> Self {
        Self {
            frames: vec![(scope.into(), BTreeMap::new())],
        }
    }
    fn get(&self, name: &str) -> Option<usize> {
        self.frames
            .iter()
            .rev()
            .find_map(|(_, map)| map.get(name).copied())
    }
    fn scope(&self) -> &str {
        &self.frames.last().expect("scope frame").0
    }
    fn insert(&mut self, name: String, index: usize) {
        self.frames
            .last_mut()
            .expect("scope frame")
            .1
            .insert(name, index);
    }
}
// Possible exits form a union; break/continue must not masquerade as returns.
#[derive(Clone, Copy)]
struct Flow(u8);
impl Flow {
    const NEXT: u8 = 1;
    const RETURN: u8 = 2;
    const BREAK: u8 = 4;
    const CONTINUE: u8 = 8;
    fn falls_through(self) -> bool {
        self.0 & Self::NEXT != 0
    }
}

struct ExpressionContext<'a> {
    span: Span,
    locals: &'a Bindings,
    owner: &'a str,
}
struct Checker<'a> {
    budget: &'a crate::analysis::Budget,
    model: SemanticModel,
    functions: BTreeMap<String, usize>,
    reserved: BTreeSet<String>,
    imports: &'a BTreeMap<String, &'a ModuleInterface>,
    imported_ids: BTreeSet<String>,
    local: &'a ModuleInterface,
    records: &'a crate::types::RecordRegistry,
    enums: &'a crate::types::EnumRegistry,
    path: &'a str,
    type_environment: BTreeMap<String, Type>,
    return_type: Option<Type>,
    propagation_context: Option<(Span, Type)>,
    resource_initializer: Option<Span>,
    callback_argument: Option<Span>,
    captured: BTreeSet<String>,
    closure_depth: usize,
    hint_depth: std::cell::Cell<usize>,
    hint_applications: std::cell::Cell<usize>,
    application_depth: std::rc::Rc<std::cell::Cell<usize>>,
    generics: &'a crate::generics::Catalog,
}

impl Checker<'_> {
    fn retain_instantiation(
        &mut self,
        span: Span,
        target: String,
        arguments: Vec<Type>,
        function_value: bool,
    ) -> Result<(), Diagnostic> {
        for ty in &arguments {
            self.budget.charge_type(ty, span)?;
        }
        self.model.instantiations.push(Instantiation {
            span,
            target,
            arguments,
            function_value,
        });
        Ok(())
    }
    fn push_symbol(&mut self, symbol: Symbol) -> Result<usize, Diagnostic> {
        if symbol.kind != SymbolKind::Builtin {
            for ty in symbol
                .ty
                .iter()
                .chain(symbol.parameters.iter().flatten())
                .chain(symbol.type_parameters.iter())
            {
                self.budget.charge_type(ty, symbol.declaration)?;
            }
        }
        let index = self.model.symbols.len();
        self.model.symbols.push(symbol);
        Ok(index)
    }
    fn record_type(&mut self, span: Span, ty: &Type) -> Result<(), Diagnostic> {
        self.budget.charge_type(ty, span)?;
        self.model.expressions.push(TypedExpression {
            span,
            ty: ty.clone(),
        });
        Ok(())
    }

    fn annotation(
        &mut self,
        ty: &Type,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        let resolved =
            crate::types::resolve_in(ty, self.local, self.imports, &self.type_environment)?;
        match ty {
            Type::Function { parameters, result } => {
                for parameter in parameters {
                    self.annotation(parameter, locals, owner)?;
                }
                self.annotation(result, locals, owner)?;
            }
            Type::List(t) => {
                self.annotation(t, locals, owner)?;
            }
            Type::Named {
                name, arguments, ..
            } => {
                let (Type::Record { id, .. }
                | Type::Enum { id, .. }
                | Type::Opaque { id, .. }
                | Type::Resource { id, .. }
                | Type::Parameter { id, .. }) = &resolved
                else {
                    unreachable!("resolved declared type annotation");
                };
                self.reference_id(name, id, owner, locals, "type");
                for argument in arguments {
                    self.annotation(argument, locals, owner)?;
                }
            }
            _ => {}
        }
        Ok(resolved)
    }
    fn type_parameters(
        &mut self,
        names: &[Name],
        parameters: &[Type],
        owner: &str,
    ) -> Result<(), Diagnostic> {
        self.type_environment = crate::types::environment(parameters);
        for (name, ty) in names.iter().zip(parameters) {
            let Type::Parameter { id, .. } = ty else {
                unreachable!()
            };
            self.push_symbol(Symbol {
                id: id.clone(),
                name: name.text.clone(),
                kind: SymbolKind::TypeParameter,
                scope: owner.into(),
                declaration: name.span,
                ty: Some(ty.clone()),
                parameters: None,
                type_parameters: Vec::new(),
                mutable: false,
                entry_only: false,
                resource_finalizer: false,
                builtin: None,
            })?;
        }
        Ok(())
    }
    fn field(&self, ty: &Type, name: &Name) -> Result<Symbol, Diagnostic> {
        let Type::Record { id, arguments, .. } = ty else {
            return Err(crate::types::not_record(name.span));
        };
        let mut symbol = self.records[id]
            .fields
            .get(&name.text)
            .cloned()
            .ok_or_else(|| crate::types::unknown_field(name))?;
        symbol.ty = Some(crate::types::substitute(
            symbol.ty.as_ref().expect("field type"),
            id,
            arguments,
            name.span,
        )?);
        Ok(symbol)
    }
    fn specialize(&self, template: &Type, instance: &Type, span: Span) -> Result<Type, Diagnostic> {
        let (Type::Record { id, arguments, .. } | Type::Enum { id, arguments, .. }) = instance
        else {
            unreachable!()
        };
        crate::types::substitute(template, id, arguments, span)
    }
    fn instantiation(
        &mut self,
        index: usize,
        type_arguments: &[Type],
        constraints: &[(Type, Type)],
        span: Span,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Vec<Type>, Diagnostic> {
        let explicit = if type_arguments.is_empty() {
            None
        } else {
            Some(
                type_arguments
                    .iter()
                    .map(|t| self.annotation(t, locals, owner))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        };
        let symbol = &self.model.symbols[index];
        if symbol.type_parameters.is_empty() {
            if explicit.is_some() {
                return Err(Diagnostic::new(
                    "E0240",
                    "declaration does not accept type arguments",
                    span,
                ));
            }
            return Ok(Vec::new());
        }
        let mut constraints = constraints.to_vec();
        if let Some((site, error)) = &self.propagation_context
            && *site == span
            && let Some((_, template_error)) =
                symbol.ty.as_ref().and_then(crate::stdlib::result_arguments)
        {
            constraints.push((template_error.clone(), error.clone()));
        }
        let inferred = self
            .generics
            .infer(symbol, explicit.as_deref(), &constraints, span)?;
        if inferred.iter().any(crate::types::contains_resource) {
            return Err(Diagnostic::new(
                "E0273",
                "resources cannot instantiate unrestricted generic parameters",
                span,
            ));
        }
        Ok(inferred)
    }
    fn nominal_instance(
        &mut self,
        index: usize,
        type_arguments: &[Type],
        fields: &[FieldInitializer],
        variant: Option<&Name>,
        expected: Option<&Type>,
        context: ExpressionContext<'_>,
    ) -> Result<Type, Diagnostic> {
        let ExpressionContext {
            span,
            locals,
            owner,
        } = context;
        let template = self.model.symbols[index].ty.clone().expect("nominal type");
        let mut constraints = Vec::new();
        if let Some(expected) = expected {
            constraints.push((template.clone(), expected.clone()));
        }
        for field in fields {
            let ty = match &template {
                Type::Record { id, .. } => self.records[id].fields.get(&field.name.text),
                Type::Enum { id, .. } => variant
                    .and_then(|v| self.enums[id].variants.get(&v.text))
                    .and_then(|v| v.fields.fields.get(&field.name.text)),
                _ => None,
            }
            .and_then(|s| s.ty.clone());
            if let (Some(template), Some(actual)) = (ty, self.hint(&field.value, locals)) {
                constraints.push((template, actual));
            }
        }
        let arguments =
            self.instantiation(index, type_arguments, &constraints, span, locals, owner)?;
        crate::types::substitute(&template, &self.model.symbols[index].id, &arguments, span)
    }
    fn enum_selection(
        &mut self,
        enum_name: &Name,
        qualifier: &Option<Name>,
        variant: &Name,
        locals: &Bindings,
        owner: &str,
        role: &str,
    ) -> Result<Type, Diagnostic> {
        let index = self.callable_index(enum_name, qualifier.as_ref())?;
        let ty = self.model.symbols[index].ty.clone().expect("declared type");
        self.reference(enum_name, index, owner, locals, "type");
        let Type::Enum { id, .. } = &ty else {
            return Err(Diagnostic::new(
                "E0230",
                "variant selection requires an enum type",
                enum_name.span,
            ));
        };
        let info = self.enums[id].variants.get(&variant.text).ok_or_else(|| {
            Diagnostic::new(
                "E0230",
                format!("unknown enum variant '{}'", variant.text),
                variant.span,
            )
        })?;
        let id = info.symbol.id.clone();
        self.reference_id(variant, &id, owner, locals, role);
        Ok(ty)
    }
    fn variant_construct(
        &mut self,
        ty: Type,
        variant: &Name,
        fields: &[FieldInitializer],
        span: Span,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        let Type::Enum { id, .. } = &ty else {
            unreachable!("checked enum selection");
        };
        let mut seen = BTreeSet::new();
        for field in fields {
            if !seen.insert(field.name.text.as_str()) {
                return Err(Diagnostic::new(
                    "E0222",
                    "duplicate variant initializer",
                    field.name.span,
                ));
            }
            let symbol = self.enums[id].variants[&variant.text]
                .fields
                .fields
                .get(&field.name.text)
                .cloned()
                .ok_or_else(|| crate::types::unknown_field(&field.name))?;
            self.reference_id(&field.name, &symbol.id, owner, locals, "initialize");
            let expected = self.specialize(
                symbol.ty.as_ref().expect("field type"),
                &ty,
                field.name.span,
            )?;
            self.expression_expected(&field.value, locals, owner, Some(&expected))?;
        }
        if self.enums[id].variants[&variant.text].fields.fields.len() != seen.len() {
            return Err(Diagnostic::new(
                "E0223",
                "missing variant constructor fields",
                span,
            ));
        }
        Ok(ty)
    }
    fn match_statement(
        &mut self,
        value: &Expr,
        arms: &[MatchArm],
        locals: &mut Bindings,
        owner: &str,
        result: Option<Type>,
        loops: usize,
    ) -> Result<Flow, Diagnostic> {
        let expected = self.expression(value, locals, owner)?;
        let Type::Enum { id, .. } = &expected else {
            return Err(Diagnostic::new(
                "E0235",
                "match requires an enum value",
                value.span,
            ));
        };
        let mut seen = BTreeSet::new();
        let mut flow = Flow(0);
        for arm in arms {
            let pattern = &arm.pattern;
            let scope = format!("m{}", arm.span.start);
            self.model.scopes.push(Scope {
                id: scope.clone(),
                parent: Some(locals.scope().into()),
                owner: owner.into(),
                span: arm.span,
            });
            locals.frames.push((scope, BTreeMap::new()));
            let ty = self.enum_selection(
                &pattern.enum_name,
                &pattern.qualifier,
                &pattern.variant,
                locals,
                owner,
                "pattern",
            )?;
            let ty = self.specialize(&ty, &expected, pattern.enum_name.span)?;
            self.require(expected.clone(), ty, pattern.enum_name.span)?;
            if !seen.insert(pattern.variant.text.as_str()) {
                return Err(Diagnostic::new(
                    "E0234",
                    "duplicate match variant",
                    pattern.variant.span,
                ));
            }
            let mut fields = BTreeSet::new();
            for field in &pattern.fields {
                if !fields.insert(field.name.text.as_str()) {
                    return Err(Diagnostic::new(
                        "E0222",
                        "duplicate pattern field",
                        field.name.span,
                    ));
                }
                let symbol = self.enums[id].variants[&pattern.variant.text]
                    .fields
                    .fields
                    .get(&field.name.text)
                    .cloned()
                    .ok_or_else(|| crate::types::unknown_field(&field.name))?;
                self.reference_id(&field.name, &symbol.id, owner, locals, "pattern");
                if field.binding.text != "_" {
                    let index = self.declare(
                        &field.binding,
                        SymbolKind::PatternBinding,
                        locals.scope(),
                        self.specialize(
                            symbol.ty.as_ref().expect("field type"),
                            &expected,
                            field.name.span,
                        )?,
                        locals,
                    )?;
                    locals.insert(field.binding.text.clone(), index);
                }
            }
            if fields.len()
                != self.enums[id].variants[&pattern.variant.text]
                    .fields
                    .fields
                    .len()
            {
                return Err(Diagnostic::new(
                    "E0223",
                    "match pattern must bind or discard every variant field",
                    arm.span,
                ));
            }
            let branch =
                self.statements(&arm.body.statements, locals, owner, result.clone(), loops)?;
            locals.frames.pop();
            flow.0 |= branch.0;
        }
        if seen.len() != self.enums[id].variants.len() {
            let missing = self.enums[id]
                .order
                .iter()
                .filter(|name| !seen.contains(name.as_str()))
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            return Err(Diagnostic::new(
                "E0233",
                format!("non-exhaustive match; missing variants: {missing}"),
                value.span,
            ));
        }
        Ok(flow)
    }
    fn callable_index(
        &mut self,
        callee: &Name,
        qualifier: Option<&Name>,
    ) -> Result<usize, Diagnostic> {
        let key = qualifier.map_or_else(
            || callee.text.clone(),
            |q| format!("{}.{}", q.text, callee.text),
        );
        if let Some(index) = self.functions.get(&key) {
            return Ok(*index);
        }
        let mut symbol = self.callable(callee, qualifier).cloned().ok_or_else(|| {
            Diagnostic::new(
                "E0207",
                format!("unknown function or constructor '{key}'"),
                callee.span,
            )
        })?;
        if let Some(index) = self.model.symbols.iter().position(|s| s.id == symbol.id) {
            self.functions.insert(key, index);
            return Ok(index);
        }
        symbol.name = key.clone();
        self.imported_ids.insert(symbol.id.clone());
        let index = self.model.symbols.len();
        self.push_symbol(symbol)?;
        self.functions.insert(key, index);
        Ok(index)
    }
    fn construct(
        &mut self,
        index: usize,
        ty: Type,
        fields: &[FieldInitializer],
        span: Span,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        if self.model.symbols[index].kind != SymbolKind::Record {
            return Err(Diagnostic::new(
                "E0224",
                "named field construction requires a record type",
                span,
            ));
        }
        let Type::Record { id, .. } = &ty else {
            unreachable!("record type");
        };
        let mut seen = BTreeSet::new();
        for field in fields {
            if !seen.insert(field.name.text.as_str()) {
                return Err(Diagnostic::new(
                    "E0222",
                    format!("duplicate field '{}'", field.name.text),
                    field.name.span,
                ));
            }
            let symbol = self.field(&ty, &field.name)?.clone();
            self.reference_id(&field.name, &symbol.id, owner, locals, "initialize");
            self.expression_expected(&field.value, locals, owner, symbol.ty.as_ref())?;
        }
        let missing: Vec<_> = self.records[id]
            .order
            .iter()
            .filter(|name| !seen.contains(name.as_str()))
            .cloned()
            .collect();
        if !missing.is_empty() {
            return Err(Diagnostic::new(
                "E0223",
                format!("missing record fields: {}", missing.join(", ")),
                span,
            ));
        }
        Ok(ty)
    }
    fn callable(&self, callee: &Name, qualifier: Option<&Name>) -> Option<&Symbol> {
        if let Some(qualifier) = qualifier {
            self.imports.get(&qualifier.text)?.get(&callee.text)
        } else {
            self.functions
                .get(&callee.text)
                .map(|i| &self.model.symbols[*i])
        }
    }
    fn declare(
        &mut self,
        name: &Name,
        kind: SymbolKind,
        scope: &str,
        ty: Type,
        locals: &Bindings,
    ) -> Result<usize, Diagnostic> {
        if self.functions.contains_key(&name.text)
            || self.reserved.contains(&name.text)
            || locals.get(&name.text).is_some()
            || self.type_environment.contains_key(&name.text)
        {
            return Err(Diagnostic::new(
                "E0201",
                format!("name '{}' is already defined", name.text),
                name.span,
            )
            .help("the prototype forbids shadowing within a scope and shadowing function names"));
        }
        let index = self.model.symbols.len();
        self.push_symbol(Symbol {
            id: crate::types::id(self.path, name.span.start),
            name: name.text.clone(),
            kind,
            scope: scope.into(),
            declaration: name.span,
            ty: Some(ty),
            parameters: None,
            type_parameters: Vec::new(),
            mutable: false,
            entry_only: false,
            resource_finalizer: false,
            builtin: None,
        })?;
        Ok(index)
    }
    fn reference(&mut self, name: &Name, index: usize, owner: &str, locals: &Bindings, role: &str) {
        let id = self.model.symbols[index].id.clone();
        self.reference_id(name, &id, owner, locals, role);
    }
    fn reference_id(&mut self, name: &Name, id: &str, owner: &str, locals: &Bindings, role: &str) {
        self.model.references.push(Reference {
            span: name.span,
            symbol_id: id.into(),
            owner: owner.into(),
            scope: locals.scope().into(),
            role: role.into(),
        });
        self.model.dependencies.push(Dependency {
            from: owner.into(),
            to: id.into(),
            kind: role.into(),
        });
    }
    fn require(&self, expected: Type, actual: Type, span: Span) -> Result<(), Diagnostic> {
        if expected == actual {
            Ok(())
        } else {
            Err(Diagnostic::new(
                "E0203",
                format!("expected {expected}, found {actual}"),
                span,
            )
            .help("implicit type conversions are not part of this experimental subset"))
        }
    }
    fn block(
        &mut self,
        body: &Block,
        locals: &mut Bindings,
        owner: &str,
        result: Option<Type>,
        loops: usize,
    ) -> Result<Flow, Diagnostic> {
        let scope = format!("b{}", body.span.start);
        self.model.scopes.push(Scope {
            id: scope.clone(),
            parent: Some(locals.scope().into()),
            owner: owner.into(),
            span: body.span,
        });
        locals.frames.push((scope, BTreeMap::new()));
        let result = self.statements(&body.statements, locals, owner, result, loops);
        locals.frames.pop();
        result
    }
    fn statements(
        &mut self,
        statements: &[Stmt],
        locals: &mut Bindings,
        owner: &str,
        result: Option<Type>,
        loops: usize,
    ) -> Result<Flow, Diagnostic> {
        let mut flow = Flow(Flow::NEXT);
        for statement in statements {
            if !flow.falls_through() {
                return Err(Diagnostic::new(
                    "E0204",
                    "unreachable statement after control flow terminates this path",
                    statement.span,
                ));
            }
            let next = self.statement(statement, locals, owner, result.clone(), loops)?;
            flow = Flow((flow.0 & !Flow::NEXT) | next.0);
        }
        Ok(flow)
    }
    fn using_statement(
        &mut self,
        data: &Using,
        span: Span,
        locals: &mut Bindings,
        owner: &str,
        result: Option<Type>,
        loops: usize,
    ) -> Result<Flow, Diagnostic> {
        let Using {
            name,
            value,
            body,
            error,
            else_body,
        } = data;

        if !matches!(value.kind, ExprKind::Call { .. }) {
            return Err(Diagnostic::new(
                "E0272",
                "using requires a resource acquisition call and an explicit else error block",
                value.span,
            ));
        }
        let previous = self.resource_initializer.replace(value.span);
        let opened = self.expression(value, locals, owner);
        self.resource_initializer = previous;
        let opened = opened?;
        let Some(protocol) = crate::stdlib::resource_protocol(&opened) else {
            return Err(Diagnostic::new(
                "E0272",
                "using requires compiler-owned std:fs.ReadOpenResult or WriteOpenResult",
                value.span,
            ));
        };
        let resource = protocol.resource_type();
        let error_type = protocol.error_type();
        let Type::Resource { id, .. } = &resource else {
            unreachable!()
        };
        let keyword = Span::new(span.start, span.start + 5);
        let keyword_name = Name {
            text: "using".into(),
            span: keyword,
        };
        self.reference_id(&keyword_name, id, owner, locals, "resource");
        let mut ids: [Option<String>; 2] = [None, None];
        let mut exits = 0;
        for (i, (binding, branch, ty, kind)) in [
            (name, body, resource.clone(), SymbolKind::ResourceBinding),
            (
                error,
                else_body,
                error_type.clone(),
                SymbolKind::PatternBinding,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let scope = format!("m{}", binding.span.start);
            self.model.scopes.push(Scope {
                id: scope.clone(),
                parent: Some(locals.scope().into()),
                owner: owner.into(),
                span: Span::new(binding.span.start, branch.span.end),
            });
            locals.frames.push((scope, BTreeMap::new()));
            if i == 0 || binding.text != "_" {
                let index = self.declare(binding, kind, locals.scope(), ty, locals)?;
                ids[i] = Some(self.model.symbols[index].id.clone());
                locals.insert(binding.text.clone(), index);
            }
            let outcome = self.statements(&branch.statements, locals, owner, result.clone(), loops);
            locals.frames.pop();
            exits |= outcome?.0;
        }
        for ty in [&resource, &opened, &error_type] {
            self.budget.charge_type(ty, keyword)?;
        }
        self.model.resource_scopes.push(ResourceScope {
            keyword,
            initializer: value.span,
            body: body.span,
            else_body: else_body.span,
            owner: owner.into(),
            binding: ids[0].clone().expect("resource binding"),
            error_binding: ids[1].clone(),
            resource_type: resource,
            open_type: opened,
            error_type,
            release: "scope_exit_all_control_paths".into(),
            protocol,
            finalization: protocol.finalization().into(),
        });
        Ok(Flow(exits))
    }
    fn statement(
        &mut self,
        statement: &Stmt,
        locals: &mut Bindings,
        owner: &str,
        result: Option<Type>,
        loops: usize,
    ) -> Result<Flow, Diagnostic> {
        match &statement.kind {
            StmtKind::Using { data } => {
                return self.using_statement(data, statement.span, locals, owner, result, loops);
            }
            StmtKind::Binding {
                name,
                mutable,
                annotation,
                value,
            } => {
                let annotation = annotation
                    .as_ref()
                    .map(|t| self.annotation(t, locals, owner))
                    .transpose()?;
                let ty = self.expression_expected(value, locals, owner, annotation.as_ref())?;
                if crate::types::contains_resource(&ty) {
                    return Err(crate::types::resource_escape(value.span));
                }
                let index = self.declare(name, SymbolKind::Variable, locals.scope(), ty, locals)?;
                self.model.symbols[index].mutable = *mutable;
                locals.insert(name.text.clone(), index);
            }
            StmtKind::Assign { name, path, value } => {
                let index = locals.get(&name.text).ok_or_else(|| {
                    Diagnostic::new("E0206", format!("unknown value '{}'", name.text), name.span)
                })?;
                if self.captured.contains(&self.model.symbols[index].id) {
                    return Err(Diagnostic::new(
                        "E0293",
                        "closure captures are immutable copies",
                        name.span,
                    )
                    .help("copy the capture into a local var before changing it"));
                }
                if !self.model.symbols[index].mutable {
                    return Err(Diagnostic::new(
                        "E0210",
                        format!("cannot assign to immutable binding '{}'", name.text),
                        name.span,
                    )
                    .help("declare an explicitly mutable local with var"));
                }
                self.reference(name, index, owner, locals, "write");
                let mut expected = self.model.symbols[index].ty.clone().expect("binding type");
                for projection in path {
                    expected = match projection {
                        Projection::Index { index: at } => {
                            self.expression_expected(at, locals, owner, Some(&Type::Int))?;
                            if let Type::List(element) = expected {
                                *element
                            } else {
                                return Err(Diagnostic::new(
                                    "E0213",
                                    "indexed assignment requires a List",
                                    name.span,
                                ));
                            }
                        }
                        Projection::Field { name } => {
                            let field = self.field(&expected, name)?.clone();
                            self.reference_id(name, &field.id, owner, locals, "write");
                            field.ty.expect("field type")
                        }
                    };
                }
                self.expression_expected(value, locals, owner, Some(&expected))?;
            }
            StmtKind::Block { body } => return self.block(body, locals, owner, result, loops),
            StmtKind::Match { value, arms } => {
                return self.match_statement(value, arms, locals, owner, result, loops);
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let ty = self.expression(condition, locals, owner)?;
                self.require(Type::Bool, ty, condition.span)?;
                let yes = self.block(then_branch, locals, owner, result.clone(), loops)?;
                let no = if let Some(otherwise) = else_branch {
                    self.statement(otherwise, locals, owner, result, loops)?
                } else {
                    Flow(Flow::NEXT)
                };
                return Ok(Flow(yes.0 | no.0));
            }
            StmtKind::For {
                name,
                collection,
                body,
            } => {
                let ty = self.expression(collection, locals, owner)?;
                let element = match ty {
                    Type::List(element) => *element,
                    Type::Text => Type::Text,
                    _ => {
                        return Err(Diagnostic::new(
                            "E0297",
                            "for iteration requires List or Text",
                            collection.span,
                        ));
                    }
                };
                if crate::types::contains_resource(&element) {
                    return Err(crate::types::resource_escape(collection.span));
                }
                let scope = format!("i{}", name.span.start);
                self.model.scopes.push(Scope {
                    id: scope.clone(),
                    parent: Some(locals.scope().into()),
                    owner: owner.into(),
                    span: Span::new(name.span.start, body.span.end),
                });
                locals.frames.push((scope, BTreeMap::new()));
                let flow = (|| {
                    let index = self.declare(
                        name,
                        SymbolKind::LoopBinding,
                        locals.scope(),
                        element,
                        locals,
                    )?;
                    locals.insert(name.text.clone(), index);
                    self.statements(&body.statements, locals, owner, result, loops + 1)
                })();
                locals.frames.pop();
                let flow = flow?;
                return Ok(Flow(Flow::NEXT | (flow.0 & Flow::RETURN)));
            }
            StmtKind::While { condition, body } => {
                let ty = self.expression(condition, locals, owner)?;
                self.require(Type::Bool, ty, condition.span)?;
                let flow = self.block(body, locals, owner, result, loops + 1)?;
                return Ok(Flow(Flow::NEXT | (flow.0 & Flow::RETURN)));
            }
            StmtKind::Break => {
                if loops == 0 {
                    return Err(Diagnostic::new(
                        "E0211",
                        "break is only valid inside a loop",
                        statement.span,
                    ));
                }
                return Ok(Flow(Flow::BREAK));
            }
            StmtKind::Continue => {
                if loops == 0 {
                    return Err(Diagnostic::new(
                        "E0212",
                        "continue is only valid inside a loop",
                        statement.span,
                    ));
                }
                return Ok(Flow(Flow::CONTINUE));
            }
            StmtKind::Return { value } => {
                let expected = result.ok_or_else(|| {
                    Diagnostic::new(
                        "E0205",
                        "return is only valid inside a function",
                        statement.span,
                    )
                })?;
                let actual = if let Some(value) = value {
                    self.expression_expected(value, locals, owner, Some(&expected))?
                } else {
                    Type::Unit
                };
                self.require(
                    expected,
                    actual,
                    value.as_ref().map_or(statement.span, |v| v.span),
                )?;
                return Ok(Flow(Flow::RETURN));
            }
            StmtKind::Expression { value } => {
                let ty = self.expression(value, locals, owner)?;
                if crate::stdlib::result_arguments(&ty).is_some() {
                    return Err(Diagnostic::new(
                        "E0254",
                        "a Result expression cannot be silently discarded",
                        value.span,
                    )
                    .help(
                        "bind, return, match, propagate with ?, or explicitly call result.discard",
                    ));
                }
            }
        }
        Ok(Flow(Flow::NEXT))
    }
    fn expression(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        self.expression_expected(expr, locals, owner, None)
    }
    // Hints supply context only. Every expression is still checked once below;
    // a hint never validates a name, operator, argument or skipped branch.
    fn hint(&self, expr: &Expr, locals: &Bindings) -> Option<Type> {
        let application = matches!(
            expr.kind,
            ExprKind::Call { .. } | ExprKind::Construct { .. } | ExprKind::Variant { .. }
        );
        if self.hint_depth.get() >= 64 || (application && self.hint_applications.get() >= 32) {
            return None;
        }
        struct Guard<'a>(
            &'a std::cell::Cell<usize>,
            Option<&'a std::cell::Cell<usize>>,
        );
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(self.0.get() - 1);
                if let Some(applications) = self.1 {
                    applications.set(applications.get() - 1);
                }
            }
        }
        self.hint_depth.set(self.hint_depth.get() + 1);
        if application {
            self.hint_applications.set(self.hint_applications.get() + 1);
        }
        let _guard = Guard(
            &self.hint_depth,
            if application {
                Some(&self.hint_applications)
            } else {
                None
            },
        );
        self.hint_inner(expr, locals)
    }
    fn hint_inner(&self, expr: &Expr, locals: &Bindings) -> Option<Type> {
        match &expr.kind {
            ExprKind::Closure { data } => self.closure_hint(data),
            ExprKind::FunctionReference {
                callee,
                qualifier,
                type_arguments,
            } => {
                self.function_reference_hint(callee, qualifier.as_ref(), type_arguments, expr.span)
            }
            ExprKind::Int { .. } => Some(Type::Int),
            ExprKind::Bool { .. } => Some(Type::Bool),
            ExprKind::Text { .. } => Some(Type::Text),
            ExprKind::Name { name } => locals
                .get(&name.text)
                .and_then(|i| self.model.symbols[i].ty.clone()),
            ExprKind::List { elements } => elements
                .iter()
                .find_map(|e| self.hint(e, locals))
                .map(|t| Type::List(Box::new(t))),
            ExprKind::Index { collection, .. } => match self.hint(collection, locals)? {
                Type::List(t) => Some(*t),
                Type::Text => Some(Type::Text),
                _ => None,
            },
            ExprKind::Field { record, name } => self
                .hint(record, locals)
                .and_then(|t| self.field(&t, name).ok())
                .and_then(|s| s.ty.clone()),
            ExprKind::Propagate { operand, .. } => {
                let ty = self.hint(operand, locals)?;
                crate::stdlib::result_arguments(&ty).map(|(value, _)| value.clone())
            }
            ExprKind::Construct {
                callee,
                qualifier,
                type_arguments,
                fields,
            } => {
                let symbol = self.callable(callee, qualifier.as_ref())?;
                self.nominal_hint(symbol, type_arguments, fields, None, locals)
            }
            ExprKind::Variant {
                enum_name,
                qualifier,
                type_arguments,
                variant,
                fields,
            } => {
                let symbol = self.callable(enum_name, qualifier.as_ref())?;
                self.nominal_hint(symbol, type_arguments, fields, Some(variant), locals)
            }
            ExprKind::Unary { op, .. } => Some(match op {
                UnaryOp::Negate => Type::Int,
                UnaryOp::Not => Type::Bool,
            }),
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Add => self.hint(left, locals).or_else(|| self.hint(right, locals)),
                BinaryOp::Subtract
                | BinaryOp::Multiply
                | BinaryOp::Divide
                | BinaryOp::Remainder => Some(Type::Int),
                _ => Some(Type::Bool),
            },
            ExprKind::Call {
                callee,
                qualifier,
                type_arguments,
                arguments,
            } => {
                if qualifier.is_none()
                    && let Some(index) = locals.get(&callee.text)
                {
                    return match self.model.symbols[index].ty.as_ref()? {
                        Type::Function { result, .. } => Some((**result).clone()),
                        _ => None,
                    };
                }
                let symbol = self.callable(callee, qualifier.as_ref())?;
                if symbol.kind == SymbolKind::Record {
                    return self.nominal_hint(symbol, type_arguments, &[], None, locals);
                }
                if symbol.type_parameters.is_empty() {
                    return symbol.ty.clone().or_else(|| {
                        match symbol.builtin.as_ref()?.intrinsic {
                            Intrinsic::Push => arguments
                                .first()
                                .and_then(|a| self.hint(a, locals))
                                .or_else(|| {
                                    arguments
                                        .get(1)
                                        .and_then(|a| self.hint(a, locals))
                                        .map(|t| Type::List(Box::new(t)))
                                }),
                            Intrinsic::Slice => {
                                arguments.first().and_then(|a| self.hint(a, locals))
                            }
                            _ => None,
                        }
                    });
                }
                let constraints: Vec<_> = symbol
                    .parameters
                    .as_ref()?
                    .iter()
                    .zip(arguments)
                    .filter_map(|(t, e)| self.hint(e, locals).map(|a| (t.clone(), a)))
                    .collect();
                let args = self.hint_arguments(symbol, type_arguments, &constraints, expr.span)?;
                crate::types::substitute(symbol.ty.as_ref()?, &symbol.id, &args, expr.span).ok()
            }
        }
    }
    fn function_reference_hint(
        &self,
        callee: &Name,
        qualifier: Option<&Name>,
        type_arguments: &[Type],
        span: Span,
    ) -> Option<Type> {
        let symbol = self.callable(callee, qualifier)?;
        if symbol.kind != SymbolKind::Function || symbol.builtin.is_some() {
            return None;
        }
        let ty = Type::Function {
            parameters: symbol.parameters.clone()?,
            result: Box::new(symbol.ty.clone()?),
        };
        let args = self.hint_arguments(symbol, type_arguments, &[], span)?;
        crate::types::substitute(&ty, &symbol.id, &args, span).ok()
    }
    fn hint_arguments(
        &self,
        symbol: &Symbol,
        explicit: &[Type],
        constraints: &[(Type, Type)],
        span: Span,
    ) -> Option<Vec<Type>> {
        let explicit = if explicit.is_empty() {
            None
        } else {
            Some(
                explicit
                    .iter()
                    .map(|t| {
                        crate::types::resolve_in(
                            t,
                            self.local,
                            self.imports,
                            &self.type_environment,
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?,
            )
        };
        if symbol.type_parameters.is_empty() {
            return if explicit.is_none() {
                Some(Vec::new())
            } else {
                None
            };
        }
        self.generics
            .infer(symbol, explicit.as_deref(), constraints, span)
            .ok()
    }
    fn nominal_hint(
        &self,
        symbol: &Symbol,
        explicit: &[Type],
        fields: &[FieldInitializer],
        variant: Option<&Name>,
        locals: &Bindings,
    ) -> Option<Type> {
        let template = symbol.ty.as_ref()?;
        let mut constraints = Vec::new();
        for field in fields {
            let ty = match template {
                Type::Record { id, .. } => self.records[id].fields.get(&field.name.text),
                Type::Enum { id, .. } => variant
                    .and_then(|v| self.enums[id].variants.get(&v.text))
                    .and_then(|v| v.fields.fields.get(&field.name.text)),
                _ => None,
            }
            .and_then(|s| s.ty.clone());
            if let (Some(ty), Some(actual)) = (ty, self.hint(&field.value, locals)) {
                constraints.push((ty, actual));
            }
        }
        let args = self.hint_arguments(symbol, explicit, &constraints, symbol.declaration)?;
        crate::types::substitute(template, &symbol.id, &args, symbol.declaration).ok()
    }
    fn expression_expected(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        struct ApplicationGuard(Option<std::rc::Rc<std::cell::Cell<usize>>>);
        impl Drop for ApplicationGuard {
            fn drop(&mut self) {
                if let Some(depth) = &self.0 {
                    depth.set(depth.get() - 1);
                }
            }
        }
        let application = matches!(
            expr.kind,
            ExprKind::Call { .. } | ExprKind::Construct { .. } | ExprKind::Variant { .. }
        );
        let _guard = if application {
            if self.application_depth.get() >= 32 {
                return Err(Diagnostic::new(
                    "E0244",
                    "nested application checking exceeds limit (32); introduce intermediate bindings",
                    expr.span,
                ));
            }
            self.application_depth.set(self.application_depth.get() + 1);
            ApplicationGuard(Some(self.application_depth.clone()))
        } else {
            ApplicationGuard(None)
        };
        if matches!(expr.kind, ExprKind::Propagate { .. }) {
            return self.propagation_expression(expr, locals, owner, expected);
        }
        if matches!(expr.kind, ExprKind::Unary { .. }) {
            return self.unary_expression(expr, locals, owner, expected);
        }
        if matches!(expr.kind, ExprKind::Binary { .. }) {
            return self.binary_expression(expr, locals, owner, expected);
        }
        let ty = match &expr.kind {
            ExprKind::Int { .. } => Type::Int,
            ExprKind::Bool { .. } => Type::Bool,
            ExprKind::Text { .. } => Type::Text,
            ExprKind::List { elements } => {
                let element = match expected {
                    Some(Type::List(t)) => Some((**t).clone()),
                    _ => elements.iter().find_map(|e| self.hint(e, locals)),
                }
                .ok_or_else(|| {
                    Diagnostic::new(
                        "E0214",
                        "cannot infer the element type of an empty list",
                        expr.span,
                    )
                    .help("provide List<T> context with an annotation, argument, return type or another list element")
                })?;
                if element.depth() >= 32 {
                    return Err(Diagnostic::new(
                        "E0217",
                        "inferred type nesting exceeds prototype limit (32)",
                        expr.span,
                    ));
                }
                for item in elements {
                    self.expression_expected(item, locals, owner, Some(&element))?;
                }
                Type::List(Box::new(element))
            }
            ExprKind::Index { collection, index } => {
                let context = expected.map(|t| Type::List(Box::new(t.clone())));
                let base = self.expression_expected(
                    collection,
                    locals,
                    owner,
                    if self.hint(collection, locals).is_none() {
                        context.as_ref()
                    } else {
                        None
                    },
                )?;
                self.expression_expected(index, locals, owner, Some(&Type::Int))?;
                match base {
                    Type::List(t) => *t,
                    Type::Text => Type::Text,
                    _ => {
                        return Err(Diagnostic::new(
                            "E0213",
                            "indexing requires Text or List",
                            collection.span,
                        ));
                    }
                }
            }
            ExprKind::Field { record, name } => {
                let base = self.expression(record, locals, owner)?;
                let field = self.field(&base, name)?.clone();
                self.reference_id(name, &field.id, owner, locals, "read");
                field.ty.expect("field type")
            }
            ExprKind::Construct {
                callee,
                qualifier,
                type_arguments,
                fields,
            } => {
                let index = self.callable_index(callee, qualifier.as_ref())?;
                if self.model.symbols[index].kind != SymbolKind::Record {
                    return Err(Diagnostic::new(
                        "E0224",
                        "named field construction requires a record type",
                        expr.span,
                    ));
                }
                self.reference(callee, index, owner, locals, "construct");
                let ty = self.nominal_instance(
                    index,
                    type_arguments,
                    fields,
                    None,
                    expected,
                    ExpressionContext {
                        span: expr.span,
                        locals,
                        owner,
                    },
                )?;
                self.construct(index, ty, fields, expr.span, locals, owner)?
            }
            ExprKind::Variant {
                enum_name,
                qualifier,
                type_arguments,
                variant,
                fields,
            } => {
                self.enum_selection(enum_name, qualifier, variant, locals, owner, "construct")?;
                let index = self.callable_index(enum_name, qualifier.as_ref())?;
                let ty = self.nominal_instance(
                    index,
                    type_arguments,
                    fields,
                    Some(variant),
                    expected,
                    ExpressionContext {
                        span: expr.span,
                        locals,
                        owner,
                    },
                )?;
                self.variant_construct(ty, variant, fields, expr.span, locals, owner)?
            }
            ExprKind::Name { name } => {
                let index = locals.get(&name.text).ok_or_else(|| {
                    Diagnostic::new(
                        "E0206",
                        format!("unknown value '{}'", name.text),
                        name.span,
                    )
                    .help("values are visible after declaration; named functions have no captures and closures require explicit capture lists")
                })?;
                let ty = self.model.symbols[index].ty.clone().expect("value type");
                self.reference(
                    name,
                    index,
                    owner,
                    locals,
                    if matches!(ty, Type::Resource { .. }) {
                        "borrow"
                    } else if self.callback_argument == Some(name.span) {
                        "callback"
                    } else if self.captured.contains(&self.model.symbols[index].id) {
                        "capture_read"
                    } else {
                        "read"
                    },
                );
                ty
            }
            ExprKind::FunctionReference { .. } => {
                self.function_reference(expr, locals, owner, expected)?
            }
            ExprKind::Closure { data } => {
                self.closure_expression(data, expr.span, locals, owner)?
            }
            ExprKind::Propagate { .. } => unreachable!("propagation chains handled iteratively"),
            ExprKind::Unary { .. } => unreachable!("unary chains handled iteratively"),
            ExprKind::Binary { .. } => unreachable!("left binary chains handled iteratively"),
            ExprKind::Call { .. } => self.call_expression(expr, locals, owner, expected)?,
        };
        if self.path != crate::stdlib::FS_KEY
            && crate::stdlib::resource_result(&ty)
            && self.resource_initializer != Some(expr.span)
        {
            return Err(Diagnostic::new(
                "E0270",
                "open_read may only initialize a using block",
                expr.span,
            ));
        }
        if !matches!(ty, Type::Resource { .. })
            && !crate::stdlib::resource_result(&ty)
            && crate::types::contains_resource(&ty)
        {
            return Err(crate::types::resource_escape(expr.span));
        }
        if let Some(expected) = expected {
            self.require(expected.clone(), ty.clone(), expr.span)?;
        }
        self.record_type(expr.span, &ty)?;
        Ok(ty)
    }
    fn propagation_expression(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let target = self.return_type.clone().ok_or_else(|| {
            Diagnostic::new(
                "E0250",
                "error propagation requires a function returning std:result.Result<T, E>",
                expr.span,
            )
        })?;
        let (_, target_error) = crate::stdlib::result_arguments(&target).ok_or_else(|| {
            Diagnostic::new(
                "E0250",
                "error propagation requires a function returning std:result.Result<T, E>",
                expr.span,
            )
        })?;
        let target_error = target_error.clone();
        let mut current = expr;
        let mut chain = Vec::new();
        let mut context = expected.cloned();
        while let ExprKind::Propagate { operand, operator } = &current.kind {
            if chain.len() >= 32 {
                return Err(Diagnostic::new(
                    "E0253",
                    "propagation chain exceeds type-depth limit (32)",
                    *operator,
                ));
            }
            chain.push((current.span, operand.span, *operator));
            context = context.map(|t| crate::stdlib::result_type(t, target_error.clone()));
            if context.as_ref().is_some_and(|t| t.depth() > 32) {
                return Err(Diagnostic::new(
                    "E0253",
                    "propagation context exceeds type-depth limit (32)",
                    *operator,
                ));
            }
            current = operand;
        }
        let previous = self
            .propagation_context
            .replace((current.span, target_error.clone()));
        let checked = self.expression_expected(current, locals, owner, context.as_ref());
        self.propagation_context = previous;
        let mut ty = checked?;
        for (span, operand, operator) in chain.into_iter().rev() {
            let (value, error) = crate::stdlib::result_arguments(&ty).ok_or_else(|| {
                Diagnostic::new(
                    "E0251",
                    "? requires the bundled std:result.Result<T, E> type",
                    operand,
                )
            })?;
            let value = value.clone();
            let error = error.clone();
            if error != target_error {
                return Err(Diagnostic::new("E0252", format!("propagated error type {error} differs from return error type {target_error}"), operator).help("use an explicit match to map the error before propagation"));
            }
            let id = crate::stdlib::result_id();
            let info = &self.enums[id];
            for t in [&ty, &target, &value, &error] {
                self.budget.charge_type(t, operator)?;
            }
            self.model.propagations.push(Propagation {
                operator,
                operand,
                function: owner.into(),
                result_type: ty.clone(),
                return_type: target.clone(),
                value_type: value.clone(),
                error_type: error,
                success_variant: info.variants["Ok"].symbol.id.clone(),
                success_field: info.variants["Ok"].fields.fields["value"].id.clone(),
                error_variant: info.variants["Err"].symbol.id.clone(),
                error_field: info.variants["Err"].fields.fields["error"].id.clone(),
            });
            self.reference_id(
                &Name {
                    text: "?".into(),
                    span: operator,
                },
                id,
                owner,
                locals,
                "propagate",
            );
            self.record_type(span, &value)?;
            ty = value;
        }
        if let Some(expected) = expected {
            self.require(expected.clone(), ty.clone(), expr.span)?;
        }
        Ok(ty)
    }
    fn binary_expression(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let mut current = expr;
        let mut context = expected.cloned();
        let mut chain = Vec::new();
        while let ExprKind::Binary { left, right, .. } = &current.kind {
            let hint = self
                .hint(left, locals)
                .or_else(|| self.hint(right, locals))
                .or_else(|| context.clone());
            chain.push((current, context));
            context = hint;
            current = left;
        }
        let mut a = self.expression_expected(current, locals, owner, context.as_ref())?;
        for (node, context) in chain.into_iter().rev() {
            let ExprKind::Binary { op, left, right } = &node.kind else {
                unreachable!()
            };
            self.expression_expected(right, locals, owner, Some(&a))?;
            a = self.binary_type(*op, a, left.span)?;
            if let Some(expected) = context {
                self.require(expected, a.clone(), node.span)?;
            }
            self.record_type(node.span, &a)?;
        }
        Ok(a)
    }
    fn binary_type(&self, op: BinaryOp, a: Type, span: Span) -> Result<Type, Diagnostic> {
        Ok(match op {
            BinaryOp::Add if a == Type::Text || matches!(a, Type::List(_)) => a,
            BinaryOp::And | BinaryOp::Or => {
                self.require(Type::Bool, a, span)?;
                Type::Bool
            }
            BinaryOp::Equal | BinaryOp::NotEqual
                if crate::types::printable(&a, self.records, self.enums) =>
            {
                Type::Bool
            }
            BinaryOp::Less | BinaryOp::LessEqual | BinaryOp::Greater | BinaryOp::GreaterEqual => {
                self.require(Type::Int, a, span)?;
                Type::Bool
            }
            _ => {
                self.require(Type::Int, a, span)?;
                Type::Int
            }
        })
    }
    fn unary_expression(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let mut current = expr;
        let mut required = expected.cloned();
        let mut chain = Vec::new();
        while let ExprKind::Unary { op, operand } = &current.kind {
            let ty = match op {
                UnaryOp::Negate => Type::Int,
                UnaryOp::Not => Type::Bool,
            };
            if let Some(expected) = required {
                self.require(expected, ty.clone(), current.span)?;
            }
            required = Some(ty.clone());
            chain.push((current.span, ty));
            current = operand;
        }
        self.expression_expected(current, locals, owner, required.as_ref())?;
        let ty = chain[0].1.clone();
        for (span, ty) in chain.into_iter().rev() {
            self.record_type(span, &ty)?;
        }
        Ok(ty)
    }
    // Keep call-specific temporaries outside the recursive expression frame.
    fn function_reference(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let ExprKind::FunctionReference {
            callee,
            qualifier,
            type_arguments,
        } = &expr.kind
        else {
            unreachable!()
        };
        let index = self.callable_index(callee, qualifier.as_ref())?;
        let symbol = self.model.symbols[index].clone();
        if symbol.kind != SymbolKind::Function
            || symbol.builtin.is_some()
            || symbol.entry_only
            || symbol.resource_finalizer
        {
            return Err(Diagnostic::new(
                "E0290",
                "function references require an ordinary source function",
                callee.span,
            )
            .help(
                "intrinsics, authority bootstrap and resource finalizers must be called directly",
            ));
        }
        let template = Type::Function {
            parameters: symbol.parameters.expect("function signature"),
            result: Box::new(symbol.ty.expect("return type")),
        };
        if let Type::Function { parameters, .. } = &template
            && parameters.len() > 32
        {
            return Err(Diagnostic::new(
                "E0290",
                "function values support at most 32 parameters",
                callee.span,
            ));
        }
        let constraints = expected
            .map(|t| vec![(template.clone(), t.clone())])
            .unwrap_or_default();
        let arguments = self.instantiation(
            index,
            type_arguments,
            &constraints,
            expr.span,
            locals,
            owner,
        )?;
        let ty = crate::types::substitute(&template, &symbol.id, &arguments, expr.span)?;
        if crate::types::contains_resource(&ty) {
            return Err(crate::types::resource_escape(expr.span));
        }
        self.reference(callee, index, owner, locals, "function_value");
        self.retain_instantiation(expr.span, symbol.id, arguments, true)?;
        Ok(ty)
    }
    fn indirect_call_expression(
        &mut self,
        expr: &Expr,
        index: usize,
        locals: &Bindings,
        owner: &str,
    ) -> Result<Type, Diagnostic> {
        let ExprKind::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } = &expr.kind
        else {
            unreachable!()
        };
        if !type_arguments.is_empty() {
            return Err(Diagnostic::new(
                "E0240",
                "function values are already instantiated",
                expr.span,
            ));
        }
        let Some(Type::Function { parameters, result }) = self.model.symbols[index].ty.clone()
        else {
            return Err(Diagnostic::new(
                "E0291",
                "value is not callable",
                callee.span,
            ));
        };
        self.arity(&callee.text, parameters.len(), arguments.len(), expr.span)?;
        self.reference(callee, index, owner, locals, "indirect_call");
        for (ty, argument) in parameters.iter().zip(arguments) {
            self.expression_expected(argument, locals, owner, Some(ty))?;
        }
        Ok(*result)
    }
    fn call_expression(
        &mut self,
        expr: &Expr,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let ExprKind::Call {
            callee,
            qualifier,
            arguments,
            type_arguments,
        } = &expr.kind
        else {
            unreachable!()
        };
        if qualifier.is_none()
            && let Some(index) = locals.get(&callee.text)
        {
            return self.indirect_call_expression(expr, index, locals, owner);
        }
        let key = qualifier.as_ref().map_or_else(
            || callee.text.clone(),
            |q| format!("{}.{}", q.text, callee.text),
        );
        let index = self.callable_index(callee, qualifier.as_ref())?;
        if matches!(
            self.model.symbols[index].kind,
            SymbolKind::Opaque | SymbolKind::Resource
        ) {
            return Err(Diagnostic::new(
                "E0260",
                "opaque types have no source constructor",
                callee.span,
            ));
        }
        if self.model.symbols[index].entry_only && owner != "module" {
            return Err(Diagnostic::new(
                "E0261",
                "authority bootstrap is restricted to the entry script",
                callee.span,
            )
            .help("acquire authority at the entry and pass it as an explicit function parameter"));
        }
        if self.model.symbols[index].kind == SymbolKind::Enum {
            return Err(Diagnostic::new(
                "E0230",
                "enum construction requires Type::Variant(...) ",
                callee.span,
            ));
        }
        if self.model.symbols[index].resource_finalizer
            && self.path != crate::stdlib::FS_KEY
            && arguments.len() == 1
        {
            let owned = if let ExprKind::Name { name } = &arguments[0].kind {
                locals.get(&name.text).is_some_and(|i| {
                    self.model.symbols[i].kind == SymbolKind::ResourceBinding
                        && self.model.symbols[i].ty.as_ref()
                            == Some(&crate::stdlib::fs_type("WriteFile"))
                })
            } else {
                false
            };
            if !owned {
                return Err(Diagnostic::new(
                    "E0281",
                    "writer finalization requires its direct using-owned binding",
                    arguments[0].span,
                )
                .help("borrowed helpers may write; the using owner calls fs.finish"));
            }
        }
        if self.model.symbols[index].kind == SymbolKind::Record {
            self.reference(callee, index, owner, locals, "construct");
            if !arguments.is_empty() {
                return Err(Diagnostic::new(
                    "E0224",
                    "record constructors require named fields",
                    expr.span,
                )
                .help("use TypeName(field: value, ...)"));
            }
            let ty = self.nominal_instance(
                index,
                type_arguments,
                &[],
                None,
                expected,
                ExpressionContext {
                    span: expr.span,
                    locals,
                    owner,
                },
            )?;
            let ty = self.construct(index, ty, &[], expr.span, locals, owner)?;
            return Ok(ty);
        }
        self.reference(callee, index, owner, locals, "call");
        let ty = if let Some(builtin) = self.model.symbols[index].builtin.clone() {
            if !type_arguments.is_empty() {
                return Err(Diagnostic::new(
                    "E0240",
                    "intrinsics do not accept explicit type arguments",
                    expr.span,
                ));
            }
            self.intrinsic(
                builtin.intrinsic,
                arguments,
                expr.span,
                locals,
                owner,
                expected,
            )?
        } else {
            let signature = self.model.symbols[index]
                .parameters
                .clone()
                .expect("function signature");
            self.arity(&key, signature.len(), arguments.len(), expr.span)?;
            let result = self.model.symbols[index].ty.clone().expect("return type");
            let mut constraints: Vec<_> = signature
                .iter()
                .zip(arguments)
                .filter_map(|(t, e)| self.hint(e, locals).map(|a| (t.clone(), a)))
                .collect();
            if let Some(expected) = expected {
                constraints.push((result.clone(), expected.clone()));
            }
            let args = self.instantiation(
                index,
                type_arguments,
                &constraints,
                expr.span,
                locals,
                owner,
            )?;
            let target = self.model.symbols[index].id.clone();
            let signature = signature
                .iter()
                .map(|t| crate::types::substitute(t, &target, &args, expr.span))
                .collect::<Result<Vec<_>, _>>()?;
            for (expected, argument) in signature.iter().zip(arguments) {
                self.expression_expected(argument, locals, owner, Some(expected))?;
            }
            let result = crate::types::substitute(&result, &target, &args, expr.span)?;
            self.retain_instantiation(expr.span, target, args, false)?;
            result
        };
        Ok(ty)
    }
    fn arity(
        &self,
        name: &str,
        expected: usize,
        actual: usize,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if expected == actual {
            Ok(())
        } else {
            Err(Diagnostic::new(
                "E0208",
                format!("{name} expects {expected} arguments, found {actual}"),
                span,
            ))
        }
    }
    fn intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        args: &[Expr],
        span: Span,
        locals: &Bindings,
        owner: &str,
        expected: Option<&Type>,
    ) -> Result<Type, Diagnostic> {
        let contract = intrinsic.contract();
        self.arity(
            intrinsic.name(),
            contract.parameters.len(),
            args.len(),
            span,
        )?;
        match intrinsic {
            Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold => {
                self.list_intrinsic(intrinsic, args, span, locals, owner)
            }
            Intrinsic::Print | Intrinsic::ToText => {
                let ty = self.expression(&args[0], locals, owner)?;
                if !crate::types::printable(&ty, self.records, self.enums) {
                    return Err(Diagnostic::new(
                        "E0209",
                        format!("{} expects a printable value; found {ty}", intrinsic.name()),
                        args[0].span,
                    ));
                }
                Ok(if intrinsic == Intrinsic::Print {
                    Type::Unit
                } else {
                    Type::Text
                })
            }
            Intrinsic::Len | Intrinsic::Slice => {
                let ty = self.expression_expected(
                    &args[0],
                    locals,
                    owner,
                    if intrinsic == Intrinsic::Slice {
                        expected
                    } else {
                        None
                    },
                )?;
                if ty != Type::Text && !matches!(ty, Type::List(_)) {
                    return Err(Diagnostic::new(
                        "E0215",
                        format!("{} expects Text or List; found {ty}", intrinsic.name()),
                        args[0].span,
                    ));
                }
                for argument in &args[1..] {
                    self.expression_expected(argument, locals, owner, Some(&Type::Int))?;
                }
                Ok(if intrinsic == Intrinsic::Len {
                    Type::Int
                } else {
                    ty
                })
            }
            Intrinsic::Push => {
                let context = expected
                    .cloned()
                    .or_else(|| self.hint(&args[0], locals))
                    .or_else(|| self.hint(&args[1], locals).map(|t| Type::List(Box::new(t))));
                let ty = self.expression_expected(&args[0], locals, owner, context.as_ref())?;
                let Type::List(element) = &ty else {
                    return Err(Diagnostic::new(
                        "E0215",
                        format!("push expects a List; found {ty}"),
                        args[0].span,
                    ));
                };
                self.expression_expected(&args[1], locals, owner, Some(element))?;
                Ok(ty)
            }
            _ => {
                for (argument, rule) in args.iter().zip(&contract.parameters) {
                    let TypeRule::Exact(ty) = rule else {
                        unreachable!("fixed intrinsic contract");
                    };
                    self.expression_expected(argument, locals, owner, Some(ty))?;
                }
                let TypeRule::Exact(ty) = contract.result else {
                    unreachable!("fixed intrinsic result");
                };
                Ok(ty)
            }
        }
    }
}
