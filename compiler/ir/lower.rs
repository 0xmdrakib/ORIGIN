use super::*;
use crate::{
    semantic::{SemanticModel, Symbol, SymbolKind},
    syntax::{self, Expr, ExprKind, Stmt, StmtKind, Type},
};
use std::collections::BTreeMap;
type Key = (usize, usize);
fn key(span: Span) -> Key {
    (span.start, span.end)
}
pub(super) type Input<'a> = (&'a str, &'a syntax::Program, &'a SemanticModel, &'a str);
struct Module<'a> {
    program: &'a syntax::Program,
    model: &'a SemanticModel,
    references: BTreeMap<Key, &'a str>,
    types: BTreeMap<Key, &'a Type>,
    declarations: BTreeMap<usize, &'a Symbol>,
    applications: BTreeMap<Key, &'a crate::semantic::Instantiation>,
    propagations: BTreeMap<Key, &'a crate::semantic::Propagation>,
}
#[derive(Clone, Copy)]
enum Definition<'a> {
    Script(&'a syntax::Program),
    Named(&'a syntax::Function),
    Closure(&'a syntax::Closure),
}
#[derive(Clone)]
struct Plan<'a> {
    source: SourceId,
    symbol: String,
    definition: Definition<'a>,
    creator: Option<FunctionId>,
}
impl<'a> Plan<'a> {
    fn body(&self) -> (&'a [Stmt], Span) {
        match self.definition {
            Definition::Script(p) => (&p.statements, p.span),
            Definition::Named(f) => (&f.body.statements, f.body.span),
            Definition::Closure(c) => (&c.body.statements, c.body.span),
        }
    }
}
struct Builder<'a> {
    document: Document,
    modules: Vec<Module<'a>>,
    symbols: BTreeMap<String, (&'a Symbol, SourceId)>,
    declarations: BTreeMap<String, DeclarationId>,
    variants: BTreeMap<String, VariantId>,
    fields: BTreeMap<String, FieldId>,
    parameters: BTreeMap<String, ParameterId>,
    functions: BTreeMap<String, FunctionId>,
    slots: Vec<BTreeMap<String, SlotId>>,
    plans: Vec<Plan<'a>>,
    type_index: BTreeMap<TypeNode, TypeId>,
    units: u32,
}
impl Builder<'_> {
    fn error(&self, location: Location, message: impl Into<String>) -> Error {
        failure(&self.document.sources, location, "E0700", message)
    }
    fn unit(&mut self, location: Location) -> Result<(), Error> {
        if self.units >= self.document.limits.nodes {
            return Err(failure(
                &self.document.sources,
                location,
                "E0701",
                "IR metadata unit limit exceeded",
            ));
        }
        self.units += 1;
        Ok(())
    }
    fn intern_node(&mut self, node: TypeNode, location: Location) -> Result<TypeId, Error> {
        if let Some(id) = self.type_index.get(&node) {
            self.document.stats.type_intern_hits += 1;
            return Ok(*id);
        }
        if self.document.types.len() >= self.document.limits.types as usize {
            return Err(failure(
                &self.document.sources,
                location,
                "E0701",
                "IR unique type limit exceeded",
            ));
        }
        let id = TypeId(self.document.types.len() as u32);
        self.type_index.insert(node.clone(), id);
        self.document.types.push(node);
        Ok(id)
    }
    fn intern(&mut self, ty: &Type, location: Location) -> Result<TypeId, Error> {
        let mut work = vec![(ty, false)];
        let mut values = Vec::new();
        while let Some((ty, done)) = work.pop() {
            if !done {
                work.push((ty, true));
                match ty {
                    Type::List(t) => work.push((t, false)),
                    Type::Function { parameters, result } => {
                        work.push((result, false));
                        work.extend(parameters.iter().rev().map(|t| (t, false)));
                    }
                    Type::Record { arguments, .. } | Type::Enum { arguments, .. } => {
                        work.extend(arguments.iter().rev().map(|t| (t, false)))
                    }
                    _ => {}
                }
                continue;
            }
            let mut children = |count| -> Result<Vec<TypeId>, Error> {
                if count > values.len() {
                    return Err(self.error(location, "IR type stack underflow"));
                }
                Ok(values.split_off(values.len() - count))
            };
            let node = match ty {
                Type::Int => TypeNode::Int,
                Type::Bool => TypeNode::Bool,
                Type::Text => TypeNode::Text,
                Type::Unit => TypeNode::Unit,
                Type::List(_) => TypeNode::List {
                    element: children(1)?[0],
                },
                Type::Function { parameters, .. } => {
                    let mut args = children(parameters.len() + 1)?;
                    let result = args.pop().expect("one result");
                    TypeNode::Function {
                        parameters: args,
                        result,
                    }
                }
                Type::Record { id, arguments, .. } | Type::Enum { id, arguments, .. } => {
                    TypeNode::Nominal {
                        declaration: *self.declarations.get(id).ok_or_else(|| {
                            self.error(location, "IR missing nominal declaration")
                        })?,
                        arguments: children(arguments.len())?,
                    }
                }
                Type::Opaque { id, .. } | Type::Resource { id, .. } => TypeNode::Nominal {
                    declaration: *self
                        .declarations
                        .get(id)
                        .ok_or_else(|| self.error(location, "IR missing sealed declaration"))?,
                    arguments: Vec::new(),
                },
                Type::Parameter { id, .. } => TypeNode::Parameter {
                    parameter: *self
                        .parameters
                        .get(id)
                        .ok_or_else(|| self.error(location, "IR missing rigid parameter"))?,
                },
                Type::Named { .. } => {
                    return Err(self.error(location, "IR accepts resolved types only"));
                }
            };
            values.push(self.intern_node(node, location)?);
        }
        if values.len() != 1 {
            return Err(self.error(location, "IR invalid type root"));
        }
        Ok(values[0])
    }

    fn reference(&self, source: SourceId, span: Span) -> Result<&str, Error> {
        self.modules[source.index()]
            .references
            .get(&key(span))
            .copied()
            .ok_or_else(|| self.error(Location { source, span }, "IR missing resolved reference"))
    }
    fn slot(&self, owner: FunctionId, symbol: &str, location: Location) -> Result<SlotId, Error> {
        self.slots[owner.index()]
            .get(symbol)
            .copied()
            .ok_or_else(|| self.error(location, "IR binding is outside its function frame"))
    }
    fn declared_slot(&self, owner: FunctionId, span: Span) -> Result<SlotId, Error> {
        let source = self.plans[owner.index()].source;
        let location = Location { source, span };
        let symbol = self.modules[source.index()]
            .declarations
            .get(&span.start)
            .ok_or_else(|| self.error(location, "IR missing binding declaration"))?;
        self.slot(owner, &symbol.id, location)
    }
    fn add_node(
        &mut self,
        owner: FunctionId,
        span: Span,
        ty: TypeId,
        operation: Operation,
    ) -> Result<NodeId, Error> {
        let location = Location {
            source: self.plans[owner.index()].source,
            span,
        };
        self.unit(location)?;
        let id = NodeId(self.document.nodes.len() as u32);
        self.document.nodes.push(Node {
            owner,
            location,
            ty,
            operation,
        });
        Ok(id)
    }
}

enum Walk<'a> {
    Stmt(&'a Stmt),
    Expr(&'a Expr),
}
fn expr_children(expr: &Expr) -> Vec<&Expr> {
    match &expr.kind {
        ExprKind::List { elements } => elements.iter().collect(),
        ExprKind::Index { collection, index } => vec![collection, index],
        ExprKind::Field { record, .. } => vec![record],
        ExprKind::Propagate { operand, .. } | ExprKind::Unary { operand, .. } => vec![operand],
        ExprKind::Binary { left, right, .. } => vec![left, right],
        ExprKind::Call { arguments, .. } => arguments.iter().collect(),
        ExprKind::Construct { fields, .. } | ExprKind::Variant { fields, .. } => {
            fields.iter().map(|f| &f.value).collect()
        }
        _ => Vec::new(),
    }
}
fn walk_stmt<'a>(stmt: &'a Stmt) -> Vec<Walk<'a>> {
    match &stmt.kind {
        StmtKind::Binding { value, .. }
        | StmtKind::Expression { value }
        | StmtKind::Return { value: Some(value) } => vec![Walk::Expr(value)],
        StmtKind::Assign { path, value, .. } => path
            .iter()
            .filter_map(|p| {
                if let syntax::Projection::Index { index } = p {
                    Some(Walk::Expr(index))
                } else {
                    None
                }
            })
            .chain([Walk::Expr(value)])
            .collect(),
        StmtKind::Block { body } => body.statements.iter().map(Walk::Stmt).collect(),
        StmtKind::If {
            condition,
            then_branch,
            else_branch,
        } => std::iter::once(Walk::Expr(condition))
            .chain(then_branch.statements.iter().map(Walk::Stmt))
            .chain(else_branch.iter().map(|s| Walk::Stmt(s)))
            .collect(),
        StmtKind::While { condition, body } => std::iter::once(Walk::Expr(condition))
            .chain(body.statements.iter().map(Walk::Stmt))
            .collect(),
        StmtKind::For {
            collection, body, ..
        } => std::iter::once(Walk::Expr(collection))
            .chain(body.statements.iter().map(Walk::Stmt))
            .collect(),
        StmtKind::Match { value, arms } => std::iter::once(Walk::Expr(value))
            .chain(
                arms.iter()
                    .flat_map(|a| a.body.statements.iter().map(Walk::Stmt)),
            )
            .collect(),
        StmtKind::Using { data } => std::iter::once(Walk::Expr(&data.value))
            .chain(
                data.body
                    .statements
                    .iter()
                    .chain(&data.else_body.statements)
                    .map(Walk::Stmt),
            )
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn lower(
    context: Context,
    entry: &str,
    inputs: Vec<Input<'_>>,
    analysis_budget: analysis::Report,
    limits: Limits,
) -> Result<CheckedIr, Error> {
    let sources: Vec<_> = inputs
        .iter()
        .map(|(path, _, _, text)| Source {
            path: (*path).into(),
            text: (*text).into(),
            read_only: crate::stdlib::module(path).is_some(),
        })
        .collect();
    let entry = SourceId(
        inputs
            .iter()
            .position(|(p, _, _, _)| *p == entry)
            .expect("checked entry") as u32,
    );
    let mut modules = Vec::new();
    let mut symbols = BTreeMap::new();
    for (index, (_, program, model, _)) in inputs.iter().enumerate() {
        for symbol in &model.symbols {
            if symbol.kind != SymbolKind::Builtin {
                symbols.insert(symbol.id.clone(), (symbol, SourceId(index as u32)));
            }
        }
        modules.push(Module {
            program,
            model,
            references: model
                .references
                .iter()
                .map(|r| (key(r.span), r.symbol_id.as_str()))
                .collect(),
            types: model
                .expressions
                .iter()
                .map(|e| (key(e.span), &e.ty))
                .collect(),
            declarations: model
                .symbols
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind,
                        SymbolKind::Parameter
                            | SymbolKind::Variable
                            | SymbolKind::LoopBinding
                            | SymbolKind::ResourceBinding
                            | SymbolKind::PatternBinding
                    )
                })
                .map(|s| (s.declaration.start, s))
                .collect(),
            applications: model
                .instantiations()
                .iter()
                .map(|a| (key(a.span), a))
                .collect(),
            propagations: model
                .propagations
                .iter()
                .map(|p| (key(p.operator), p))
                .collect(),
        });
    }
    let mut b = Builder {
        document: Document {
            schema_version: crate::protocol::IR_SCHEMA.into(),
            context,
            entry,
            script: FunctionId(0),
            sources,
            analysis_budget,
            limits,
            stats: Stats {
                nodes: 0,
                types: 0,
                type_intern_hits: 0,
                functions: 0,
                slots: 0,
                metadata_units: 0,
            },
            types: Vec::new(),
            parameters: Vec::new(),
            declarations: Vec::new(),
            fields: Vec::new(),
            variants: Vec::new(),
            functions: Vec::new(),
            nodes: Vec::new(),
        },
        modules,
        symbols,
        declarations: BTreeMap::new(),
        variants: BTreeMap::new(),
        fields: BTreeMap::new(),
        parameters: BTreeMap::new(),
        functions: BTreeMap::new(),
        slots: Vec::new(),
        plans: Vec::new(),
        type_index: BTreeMap::new(),
        units: 0,
    };
    b.headers()?;
    b.function_headers()?;
    for owner in 0..b.plans.len() {
        b.body(FunctionId(owner as u32))?;
    }
    b.document.stats.nodes = b.document.nodes.len() as u32;
    b.document.stats.types = b.document.types.len() as u32;
    b.document.stats.functions = b.document.functions.len() as u32;
    b.document.stats.slots = b
        .document
        .functions
        .iter()
        .map(|f| f.slots.len() as u32)
        .sum();
    b.document.stats.metadata_units = b.units;
    validate::validate(&b.document)?;
    Ok(CheckedIr {
        document: b.document,
    })
}

impl<'a> Builder<'a> {
    fn headers(&mut self) -> Result<(), Error> {
        let ordered: Vec<_> = self
            .modules
            .iter()
            .enumerate()
            .flat_map(|(i, m)| {
                m.model
                    .symbols
                    .iter()
                    .filter(|s| s.kind != SymbolKind::Builtin)
                    .map(move |s| (s, SourceId(i as u32)))
            })
            .collect();
        for (symbol, source) in &ordered {
            let location = Location {
                source: *source,
                span: symbol.declaration,
            };
            if symbol.kind == SymbolKind::TypeParameter {
                let Some(Type::Parameter { owner, index, .. }) = &symbol.ty else {
                    return Err(self.error(location, "IR malformed rigid parameter"));
                };
                self.unit(location)?;
                let id = ParameterId(self.document.parameters.len() as u32);
                self.parameters.insert(symbol.id.clone(), id);
                self.document.parameters.push(Parameter {
                    symbol: symbol.id.clone(),
                    owner: owner.clone(),
                    index: *index,
                    name: symbol.name.clone(),
                    location,
                });
            }
            let kind = match symbol.kind {
                SymbolKind::Record => DeclarationKind::Record,
                SymbolKind::Enum => DeclarationKind::Enum,
                SymbolKind::Opaque => DeclarationKind::Opaque,
                SymbolKind::Resource => DeclarationKind::Resource,
                _ => continue,
            };
            let _display_name = match &symbol.ty {
                Some(
                    Type::Record { name, .. }
                    | Type::Enum { name, .. }
                    | Type::Opaque { name, .. }
                    | Type::Resource { name, .. },
                ) => name.clone(),
                _ => return Err(self.error(location, "IR malformed nominal header")),
            };
            let runtime_name = if self.document.context == Context::Project {
                format!(
                    "{}#{}",
                    self.document.sources[source.index()].path,
                    symbol.name
                )
            } else {
                symbol.name.clone()
            };
            self.unit(location)?;
            let id = DeclarationId(self.document.declarations.len() as u32);
            self.declarations.insert(symbol.id.clone(), id);
            self.document.declarations.push(Declaration {
                symbol: symbol.id.clone(),
                name: symbol.name.clone(),
                runtime_name,
                kind,
                location,
                parameters: Vec::new(),
                fields: Vec::new(),
                variants: Vec::new(),
            });
        }
        for (symbol, source) in &ordered {
            let location = Location {
                source: *source,
                span: symbol.declaration,
            };
            if let Some(id) = self.declarations.get(&symbol.id) {
                self.document.declarations[id.index()].parameters = symbol
                    .type_parameters
                    .iter()
                    .map(|t| {
                        if let Type::Parameter { id, .. } = t {
                            self.parameters[id]
                        } else {
                            unreachable!("checked parameter")
                        }
                    })
                    .collect();
            }
            if symbol.kind == SymbolKind::Variant {
                let declaration = *self
                    .declarations
                    .get(&symbol.scope)
                    .ok_or_else(|| self.error(location, "IR missing variant owner"))?;
                self.unit(location)?;
                let id = VariantId(self.document.variants.len() as u32);
                self.variants.insert(symbol.id.clone(), id);
                self.document.variants.push(Variant {
                    symbol: symbol.id.clone(),
                    name: symbol.name.clone(),
                    declaration,
                    fields: Vec::new(),
                    location,
                });
                self.document.declarations[declaration.index()]
                    .variants
                    .push(id);
            }
        }
        for (symbol, source) in &ordered {
            if symbol.kind != SymbolKind::Field {
                continue;
            }
            let location = Location {
                source: *source,
                span: symbol.declaration,
            };
            let owner = if let Some(id) = self.declarations.get(&symbol.scope) {
                FieldOwner::Record(*id)
            } else {
                FieldOwner::Variant(
                    *self
                        .variants
                        .get(&symbol.scope)
                        .ok_or_else(|| self.error(location, "IR missing field owner"))?,
                )
            };
            let ty = self.intern(
                symbol
                    .ty
                    .as_ref()
                    .ok_or_else(|| self.error(location, "IR missing field type"))?,
                location,
            )?;
            self.unit(location)?;
            let id = FieldId(self.document.fields.len() as u32);
            self.fields.insert(symbol.id.clone(), id);
            self.document.fields.push(Field {
                symbol: symbol.id.clone(),
                name: symbol.name.clone(),
                owner,
                ty,
                location,
            });
            match owner {
                FieldOwner::Record(owner) => {
                    self.document.declarations[owner.index()].fields.push(id)
                }
                FieldOwner::Variant(owner) => self.document.variants[owner.index()].fields.push(id),
            }
        }
        let source = self.document.entry;
        let owner = if self.document.context == Context::Standalone {
            "module".into()
        } else {
            format!("{}#module", self.document.sources[source.index()].path)
        };
        self.functions.insert(owner.clone(), FunctionId(0));
        self.plans.push(Plan {
            source,
            symbol: owner,
            definition: Definition::Script(self.modules[source.index()].program),
            creator: None,
        });
        for (index, module) in self.modules.iter().enumerate() {
            for function in &module.program.functions {
                let symbol = crate::types::id(
                    if self.document.context == Context::Standalone {
                        ""
                    } else {
                        &self.document.sources[index].path
                    },
                    function.name.span.start,
                );
                let id = FunctionId(self.plans.len() as u32);
                self.functions.insert(symbol.clone(), id);
                self.plans.push(Plan {
                    source: SourceId(index as u32),
                    symbol,
                    definition: Definition::Named(function),
                    creator: None,
                });
            }
        }
        let mut owner = 0;
        while owner < self.plans.len() {
            let plan = self.plans[owner].clone();
            let mut work: Vec<_> = plan.body().0.iter().rev().map(Walk::Stmt).collect();
            while let Some(item) = work.pop() {
                match item {
                    Walk::Stmt(stmt) => work.extend(walk_stmt(stmt).into_iter().rev()),
                    Walk::Expr(expr) => {
                        if let ExprKind::Closure { data } = &expr.kind {
                            let symbol = crate::types::id(
                                if self.document.context == Context::Standalone {
                                    ""
                                } else {
                                    &self.document.sources[plan.source.index()].path
                                },
                                data.keyword.start,
                            );
                            let id = FunctionId(self.plans.len() as u32);
                            self.functions.insert(symbol.clone(), id);
                            self.plans.push(Plan {
                                source: plan.source,
                                symbol,
                                definition: Definition::Closure(data),
                                creator: Some(FunctionId(owner as u32)),
                            });
                        } else {
                            work.extend(expr_children(expr).into_iter().rev().map(Walk::Expr));
                        }
                    }
                }
            }
            owner += 1;
        }
        Ok(())
    }
    fn function_headers(&mut self) -> Result<(), Error> {
        for owner in 0..self.plans.len() {
            let plan = self.plans[owner].clone();
            let (name, location, kind) = match plan.definition {
                Definition::Script(p) => (
                    "<script>".into(),
                    Location {
                        source: plan.source,
                        span: p.span,
                    },
                    FunctionKind::Script,
                ),
                Definition::Named(f) => (
                    f.name.text.clone(),
                    Location {
                        source: plan.source,
                        span: f.name.span,
                    },
                    FunctionKind::Named,
                ),
                Definition::Closure(c) => (
                    "<closure>".into(),
                    Location {
                        source: plan.source,
                        span: c.keyword,
                    },
                    FunctionKind::Closure,
                ),
            };
            let symbol = self.symbols.get(&plan.symbol).copied().map(|(s, _)| s);
            let generic_parameters = if let Some(creator) = plan.creator {
                self.document.functions[creator.index()]
                    .generic_parameters
                    .clone()
            } else {
                symbol.map_or(Vec::new(), |s| {
                    s.type_parameters
                        .iter()
                        .map(|t| {
                            if let Type::Parameter { id, .. } = t {
                                self.parameters[id]
                            } else {
                                unreachable!()
                            }
                        })
                        .collect()
                })
            };
            let result = self.intern(
                symbol.and_then(|s| s.ty.as_ref()).unwrap_or(&Type::Unit),
                location,
            )?;
            let parameters =
                symbol
                    .and_then(|s| s.parameters.as_ref())
                    .map_or(Ok(Vec::new()), |p| {
                        p.iter()
                            .map(|t| self.intern(t, location))
                            .collect::<Result<Vec<_>, _>>()
                    })?;
            let signature =
                self.intern_node(TypeNode::Function { parameters, result }, location)?;
            let mut slots = Vec::new();
            let mut index = BTreeMap::new();
            let mut captures = Vec::new();
            if let Definition::Closure(data) = plan.definition {
                for capture in &data.captures {
                    let id = self.reference(plan.source, capture.span)?.to_owned();
                    let (s, _) = self.symbols[&id];
                    let location = Location {
                        source: plan.source,
                        span: capture.span,
                    };
                    let ty = self.intern(s.ty.as_ref().expect("capture type"), location)?;
                    self.unit(location)?;
                    let slot = SlotId(slots.len() as u32);
                    index.insert(id.clone(), slot);
                    captures.push(slot);
                    slots.push(Slot {
                        symbol: id,
                        name: s.name.clone(),
                        ty,
                        mutable: false,
                        kind: SlotKind::Capture,
                        location,
                    });
                }
            }
            let module = &self.modules[plan.source.index()];
            let scopes: BTreeMap<_, _> = module
                .model
                .scopes
                .iter()
                .map(|s| (s.id.as_str(), s.owner.as_str()))
                .collect();
            let own: Vec<_> = module
                .model
                .symbols
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind,
                        SymbolKind::Parameter
                            | SymbolKind::Variable
                            | SymbolKind::LoopBinding
                            | SymbolKind::PatternBinding
                            | SymbolKind::ResourceBinding
                    ) && scopes
                        .get(s.scope.as_str())
                        .is_some_and(|owner| *owner == plan.symbol)
                })
                .collect();
            for s in own {
                let location = Location {
                    source: plan.source,
                    span: s.declaration,
                };
                let ty = self.intern(s.ty.as_ref().expect("binding type"), location)?;
                self.unit(location)?;
                let slot = SlotId(slots.len() as u32);
                index.insert(s.id.clone(), slot);
                let kind = match s.kind {
                    SymbolKind::Parameter => SlotKind::Parameter,
                    SymbolKind::PatternBinding => SlotKind::Pattern,
                    SymbolKind::LoopBinding => SlotKind::Iteration,
                    SymbolKind::ResourceBinding => SlotKind::Resource,
                    _ => SlotKind::Local,
                };
                slots.push(Slot {
                    symbol: s.id.clone(),
                    name: s.name.clone(),
                    ty,
                    mutable: s.mutable,
                    kind,
                    location,
                });
            }
            let parameter_slots = match plan.definition {
                Definition::Script(_) => Vec::new(),
                Definition::Named(f) => f
                    .params
                    .iter()
                    .map(|p| {
                        index[&crate::types::id(
                            if self.document.context == Context::Standalone {
                                ""
                            } else {
                                &self.document.sources[plan.source.index()].path
                            },
                            p.name.span.start,
                        )]
                    })
                    .collect(),
                Definition::Closure(c) => c
                    .params
                    .iter()
                    .map(|p| {
                        index[&crate::types::id(
                            if self.document.context == Context::Standalone {
                                ""
                            } else {
                                &self.document.sources[plan.source.index()].path
                            },
                            p.name.span.start,
                        )]
                    })
                    .collect(),
            };
            let runtime_name =
                if kind == FunctionKind::Named && self.document.context == Context::Project {
                    format!("{}#{name}", self.document.sources[plan.source.index()].path)
                } else {
                    name.clone()
                };
            self.unit(location)?;
            self.document.functions.push(Function {
                symbol: plan.symbol,
                name,
                runtime_name,
                kind,
                location,
                creator: plan.creator,
                generic_parameters,
                signature,
                parameters: parameter_slots,
                captures,
                slots,
                body: NodeId(u32::MAX),
                nodes: IndexRange { start: 0, end: 0 },
                entry_only: symbol.is_some_and(|s| s.entry_only),
                resource_finalizer: symbol.is_some_and(|s| s.resource_finalizer),
            });
            self.slots.push(index);
        }
        Ok(())
    }
}

enum Task<'a> {
    Expr(&'a Expr, bool),
    Stmt(&'a Stmt, bool),
    Block(&'a [Stmt], Span, bool),
}
#[derive(Default)]
struct Nodes {
    expressions: BTreeMap<Key, NodeId>,
    statements: BTreeMap<Key, NodeId>,
    blocks: BTreeMap<Key, NodeId>,
    seeds: BTreeMap<Key, Vec<SlotId>>,
}
impl Nodes {
    fn expr(&self, e: &Expr) -> NodeId {
        self.expressions[&key(e.span)]
    }
    fn block(&self, b: &syntax::Block) -> NodeId {
        self.blocks[&key(b.span)]
    }
}
impl<'a> Builder<'a> {
    fn body(&mut self, owner: FunctionId) -> Result<(), Error> {
        let start = self.document.nodes.len() as u32;
        let plan = self.plans[owner.index()].clone();
        let (statements, span) = plan.body();
        let mut tasks = vec![Task::Block(statements, span, false)];
        let mut nodes = Nodes::default();
        let unit = self.intern_node(
            TypeNode::Unit,
            Location {
                source: plan.source,
                span,
            },
        )?;
        while let Some(task) = tasks.pop() {
            match task {
                Task::Expr(expr, false) => {
                    tasks.push(Task::Expr(expr, true));
                    tasks.extend(
                        expr_children(expr)
                            .into_iter()
                            .rev()
                            .map(|e| Task::Expr(e, false)),
                    );
                }
                Task::Expr(expr, true) => {
                    let source_ty = self.modules[plan.source.index()]
                        .types
                        .get(&key(expr.span))
                        .copied()
                        .ok_or_else(|| {
                            self.error(
                                Location {
                                    source: plan.source,
                                    span: expr.span,
                                },
                                "IR missing checked expression type",
                            )
                        })?;
                    let ty = self.intern(
                        source_ty,
                        Location {
                            source: plan.source,
                            span: expr.span,
                        },
                    )?;
                    let operation = self.expression(owner, expr, &nodes)?;
                    let id = self.add_node(owner, expr.span, ty, operation)?;
                    nodes.expressions.insert(key(expr.span), id);
                }
                Task::Block(statements, span, false) => {
                    tasks.push(Task::Block(statements, span, true));
                    tasks.extend(statements.iter().rev().map(|s| Task::Stmt(s, false)));
                }
                Task::Block(statements, span, true) => {
                    let mut locals = nodes.seeds.remove(&key(span)).unwrap_or_default();
                    for stmt in statements {
                        if let StmtKind::Binding { name, .. } = &stmt.kind {
                            locals.push(self.declared_slot(owner, name.span)?);
                        }
                    }
                    let operation = Operation::Block {
                        statements: statements
                            .iter()
                            .map(|s| nodes.statements[&key(s.span)])
                            .collect(),
                        locals,
                    };
                    let id = self.add_node(owner, span, unit, operation)?;
                    nodes.blocks.insert(key(span), id);
                }
                Task::Stmt(stmt, false) => {
                    tasks.push(Task::Stmt(stmt, true));
                    let mut children = Vec::new();
                    match &stmt.kind {
                        StmtKind::Binding { value, .. }
                        | StmtKind::Expression { value }
                        | StmtKind::Return { value: Some(value) } => {
                            children.push(Task::Expr(value, false))
                        }
                        StmtKind::Assign { path, value, .. } => {
                            for p in path {
                                if let syntax::Projection::Index { index } = p {
                                    children.push(Task::Expr(index, false));
                                }
                            }
                            children.push(Task::Expr(value, false));
                        }
                        StmtKind::Block { body } => {
                            children.push(Task::Block(&body.statements, body.span, false))
                        }
                        StmtKind::If {
                            condition,
                            then_branch,
                            else_branch,
                        } => {
                            children.extend([
                                Task::Expr(condition, false),
                                Task::Block(&then_branch.statements, then_branch.span, false),
                            ]);
                            if let Some(stmt) = else_branch {
                                children.push(Task::Stmt(stmt, false));
                            }
                        }
                        StmtKind::While { condition, body } => children.extend([
                            Task::Expr(condition, false),
                            Task::Block(&body.statements, body.span, false),
                        ]),
                        StmtKind::For {
                            name,
                            collection,
                            body,
                        } => {
                            nodes.seeds.insert(
                                key(body.span),
                                vec![self.declared_slot(owner, name.span)?],
                            );
                            children.extend([
                                Task::Expr(collection, false),
                                Task::Block(&body.statements, body.span, false),
                            ]);
                        }
                        StmtKind::Match { value, arms } => {
                            children.push(Task::Expr(value, false));
                            for arm in arms {
                                let bindings = arm
                                    .pattern
                                    .fields
                                    .iter()
                                    .filter(|f| f.binding.text != "_")
                                    .map(|f| self.declared_slot(owner, f.binding.span))
                                    .collect::<Result<Vec<_>, _>>()?;
                                nodes.seeds.insert(key(arm.body.span), bindings);
                                children.push(Task::Block(
                                    &arm.body.statements,
                                    arm.body.span,
                                    false,
                                ));
                            }
                        }
                        StmtKind::Using { data } => {
                            nodes.seeds.insert(
                                key(data.body.span),
                                vec![self.declared_slot(owner, data.name.span)?],
                            );
                            if data.error.text != "_" {
                                nodes.seeds.insert(
                                    key(data.else_body.span),
                                    vec![self.declared_slot(owner, data.error.span)?],
                                );
                            }
                            children.extend([
                                Task::Expr(&data.value, false),
                                Task::Block(&data.body.statements, data.body.span, false),
                                Task::Block(&data.else_body.statements, data.else_body.span, false),
                            ]);
                        }
                        _ => {}
                    }
                    tasks.extend(children.into_iter().rev());
                }
                Task::Stmt(stmt, true) => {
                    let operation = self.statement(owner, stmt, &nodes)?;
                    let id = self.add_node(owner, stmt.span, unit, operation)?;
                    nodes.statements.insert(key(stmt.span), id);
                }
            }
        }
        self.document.functions[owner.index()].body = nodes.blocks[&key(span)];
        self.document.functions[owner.index()].nodes = IndexRange {
            start,
            end: self.document.nodes.len() as u32,
        };
        Ok(())
    }
    fn field_id(&self, source: SourceId, span: Span) -> Result<FieldId, Error> {
        let id = self.reference(source, span)?;
        self.fields
            .get(id)
            .copied()
            .ok_or_else(|| self.error(Location { source, span }, "IR missing resolved field"))
    }
    fn variant_id(&self, source: SourceId, span: Span) -> Result<VariantId, Error> {
        let id = self.reference(source, span)?;
        self.variants
            .get(id)
            .copied()
            .ok_or_else(|| self.error(Location { source, span }, "IR missing resolved variant"))
    }
    fn application_arguments(
        &mut self,
        source: SourceId,
        span: Span,
        target: &str,
        function_value: bool,
    ) -> Result<Vec<TypeId>, Error> {
        let location = Location { source, span };
        let app = self.modules[source.index()]
            .applications
            .get(&key(span))
            .copied()
            .ok_or_else(|| self.error(location, "IR missing checked instantiation"))?;
        if app.target != target || app.function_value != function_value {
            return Err(self.error(location, "IR instantiation target mismatch"));
        }
        app.arguments
            .iter()
            .map(|t| self.intern(t, location))
            .collect()
    }
    fn initializers(
        &self,
        source: SourceId,
        fields: &[syntax::FieldInitializer],
        nodes: &Nodes,
    ) -> Result<Vec<Initializer>, Error> {
        fields
            .iter()
            .map(|f| {
                Ok(Initializer {
                    field: self.field_id(source, f.name.span)?,
                    value: nodes.expr(&f.value),
                    site: Location {
                        source,
                        span: f.name.span,
                    },
                })
            })
            .collect()
    }
    fn expression(
        &mut self,
        owner: FunctionId,
        expr: &Expr,
        nodes: &Nodes,
    ) -> Result<Operation, Error> {
        let source = self.plans[owner.index()].source;
        let loc = |span| Location { source, span };
        Ok(match &expr.kind {
            ExprKind::Int { value } => Operation::Int { value: *value },
            ExprKind::Bool { value } => Operation::Bool { value: *value },
            ExprKind::Text { value } => Operation::Text {
                value: value.clone(),
            },
            ExprKind::Name { name } => Operation::Load {
                slot: self.slot(owner, self.reference(source, name.span)?, loc(name.span))?,
                site: loc(name.span),
            },
            ExprKind::List { elements } => Operation::List {
                elements: elements.iter().map(|e| nodes.expr(e)).collect(),
            },
            ExprKind::Index { collection, index } => Operation::Index {
                collection: nodes.expr(collection),
                index: nodes.expr(index),
            },
            ExprKind::Field { record, name } => Operation::Field {
                record: nodes.expr(record),
                field: self.field_id(source, name.span)?,
                site: loc(name.span),
            },
            ExprKind::Unary { op, operand } => Operation::Unary {
                op: *op,
                operand: nodes.expr(operand),
            },
            ExprKind::Binary { op, left, right } => Operation::Binary {
                op: *op,
                left: nodes.expr(left),
                right: nodes.expr(right),
            },
            ExprKind::Propagate { operand, operator } => {
                let propagation = self.modules[source.index()]
                    .propagations
                    .get(&key(*operator))
                    .copied()
                    .ok_or_else(|| self.error(loc(*operator), "IR missing propagation proof"))?;
                Operation::Propagate {
                    operand: nodes.expr(operand),
                    operator: loc(*operator),
                    return_type: self.intern(&propagation.return_type, loc(*operator))?,
                }
            }
            ExprKind::FunctionReference { callee, .. } => {
                let target = self.reference(source, callee.span)?.to_owned();
                let function = *self.functions.get(&target).ok_or_else(|| {
                    self.error(loc(callee.span), "IR missing referenced function")
                })?;
                let type_arguments =
                    self.application_arguments(source, expr.span, &target, true)?;
                Operation::FunctionReference {
                    function,
                    type_arguments,
                    site: loc(callee.span),
                }
            }
            ExprKind::Closure { data } => {
                let symbol = crate::types::id(
                    if self.document.context == Context::Standalone {
                        ""
                    } else {
                        &self.document.sources[source.index()].path
                    },
                    data.keyword.start,
                );
                let function = self.functions[&symbol];
                let mut captures = Vec::new();
                for (index, name) in data.captures.iter().enumerate() {
                    captures.push(Capture {
                        source: self.slot(
                            owner,
                            self.reference(source, name.span)?,
                            loc(name.span),
                        )?,
                        target: self.document.functions[function.index()].captures[index],
                        site: loc(name.span),
                    });
                }
                Operation::Closure { function, captures }
            }
            ExprKind::Construct { callee, fields, .. } => Operation::Construct {
                declaration: *self
                    .declarations
                    .get(self.reference(source, callee.span)?)
                    .ok_or_else(|| self.error(loc(callee.span), "IR missing constructor"))?,
                fields: self.initializers(source, fields, nodes)?,
                site: loc(callee.span),
                call_syntax: false,
            },
            ExprKind::Variant {
                enum_name,
                variant,
                fields,
                ..
            } => Operation::Variant {
                variant: self.variant_id(source, variant.span)?,
                fields: self.initializers(source, fields, nodes)?,
                site: loc(variant.span),
                type_site: loc(enum_name.span),
            },
            ExprKind::Call {
                callee, arguments, ..
            } => {
                let target = self.reference(source, callee.span)?.to_owned();
                let args = arguments.iter().map(|a| nodes.expr(a)).collect();
                let target = if let Some(declaration) = self.declarations.get(&target) {
                    return Ok(Operation::Construct {
                        declaration: *declaration,
                        fields: Vec::new(),
                        site: loc(callee.span),
                        call_syntax: true,
                    });
                } else if let Some(name) = target.strip_prefix("builtin:") {
                    CallTarget::Intrinsic {
                        intrinsic: crate::builtins::Intrinsic::from_name(name)
                            .ok_or_else(|| self.error(loc(callee.span), "IR unknown intrinsic"))?,
                    }
                } else if let Some(function) = self.functions.get(&target).copied() {
                    CallTarget::Function {
                        function,
                        type_arguments: self
                            .application_arguments(source, expr.span, &target, false)?,
                    }
                } else {
                    CallTarget::Slot {
                        slot: self.slot(owner, &target, loc(callee.span))?,
                    }
                };
                Operation::Call {
                    target,
                    arguments: args,
                    site: loc(callee.span),
                }
            }
        })
    }
    fn statement(&self, owner: FunctionId, stmt: &Stmt, nodes: &Nodes) -> Result<Operation, Error> {
        let source = self.plans[owner.index()].source;
        let loc = |span| Location { source, span };
        Ok(match &stmt.kind {
            StmtKind::Binding { name, value, .. } => Operation::Bind {
                slot: self.declared_slot(owner, name.span)?,
                value: nodes.expr(value),
            },
            StmtKind::Assign { name, path, value } => Operation::Assign {
                slot: self.slot(owner, self.reference(source, name.span)?, loc(name.span))?,
                path: path
                    .iter()
                    .map(|p| match p {
                        syntax::Projection::Index { index } => Ok(Projection::Index {
                            index: nodes.expr(index),
                        }),
                        syntax::Projection::Field { name } => Ok(Projection::Field {
                            field: self.field_id(source, name.span)?,
                            site: loc(name.span),
                        }),
                    })
                    .collect::<Result<Vec<_>, Error>>()?,
                value: nodes.expr(value),
                site: loc(name.span),
            },
            StmtKind::Block { body } => Operation::Scope {
                body: nodes.block(body),
            },
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => Operation::If {
                condition: nodes.expr(condition),
                then_branch: nodes.block(then_branch),
                else_branch: else_branch.as_ref().map(|s| nodes.statements[&key(s.span)]),
            },
            StmtKind::While { condition, body } => Operation::While {
                condition: nodes.expr(condition),
                body: nodes.block(body),
            },
            StmtKind::For {
                name,
                collection,
                body,
            } => Operation::For {
                slot: self.declared_slot(owner, name.span)?,
                collection: nodes.expr(collection),
                body: nodes.block(body),
                site: loc(name.span),
            },
            StmtKind::Match { value, arms } => Operation::Match {
                value: nodes.expr(value),
                arms: arms
                    .iter()
                    .map(|arm| {
                        Ok(Arm {
                            variant: self.variant_id(source, arm.pattern.variant.span)?,
                            bindings: arm
                                .pattern
                                .fields
                                .iter()
                                .map(|f| {
                                    Ok(PatternBinding {
                                        field: self.field_id(source, f.name.span)?,
                                        slot: if f.binding.text == "_" {
                                            None
                                        } else {
                                            Some(self.declared_slot(owner, f.binding.span)?)
                                        },
                                        site: loc(f.binding.span),
                                        field_site: loc(f.name.span),
                                    })
                                })
                                .collect::<Result<Vec<_>, Error>>()?,
                            body: nodes.block(&arm.body),
                            location: loc(arm.span),
                            type_site: loc(arm.pattern.enum_name.span),
                            variant_site: loc(arm.pattern.variant.span),
                        })
                    })
                    .collect::<Result<Vec<_>, Error>>()?,
            },
            StmtKind::Using { data } => Operation::Using {
                slot: self.declared_slot(owner, data.name.span)?,
                value: nodes.expr(&data.value),
                body: nodes.block(&data.body),
                error: if data.error.text == "_" {
                    None
                } else {
                    Some(self.declared_slot(owner, data.error.span)?)
                },
                error_site: loc(data.error.span),
                else_body: nodes.block(&data.else_body),
                protocol: self.modules[source.index()]
                    .model
                    .resource_scopes
                    .iter()
                    .find(|r| r.keyword.start == stmt.span.start)
                    .ok_or_else(|| self.error(loc(stmt.span), "IR missing resource protocol"))?
                    .protocol,
            },
            StmtKind::Break => Operation::Break,
            StmtKind::Continue => Operation::Continue,
            StmtKind::Return { value } => Operation::Return {
                value: value.as_ref().map(|e| nodes.expr(e)),
            },
            StmtKind::Expression { value } => Operation::Discard {
                value: nodes.expr(value),
            },
        })
    }
}
