//! Reference reconstruction uses IR tables alone; this is not an IR VM.
use super::*;
use crate::syntax as ast;
pub(super) struct Raised {
    pub program: ast::Program,
    bases: Vec<usize>,
}
impl Raised {
    pub fn error(&self, d: &Document, mut diagnostic: Diagnostic) -> Error {
        for (source, base) in self.bases.iter().enumerate() {
            if diagnostic.span.start >= *base
                && diagnostic.span.end <= base + d.sources[source].text.len()
            {
                diagnostic.span.start -= base;
                diagnostic.span.end -= base;
                return Error {
                    path: d.sources[source].path.clone(),
                    diagnostic,
                };
            }
        }
        failure(
            &d.sources,
            d.functions[d.script.index()].location,
            "E0700",
            "reference diagnostic lies outside IR source map",
        )
    }
}
enum Built {
    Expr(ast::Expr),
    Stmt(ast::Stmt),
    Block(ast::Block),
}
struct Raiser<'a> {
    d: &'a Document,
    bases: Vec<usize>,
    pool: Vec<Option<Built>>,
    closures: Vec<Option<ast::Closure>>,
}
impl Raiser<'_> {
    fn span(&self, l: Location) -> Span {
        let base = self.bases[l.source.index()];
        Span::new(base + l.span.start, base + l.span.end)
    }
    fn name(&self, text: &str, l: Location) -> ast::Name {
        ast::Name {
            text: text.into(),
            span: self.span(l),
        }
    }
    fn error(&self, l: Location) -> Error {
        failure(
            &self.d.sources,
            l,
            "E0700",
            "IR reference reconstruction invariant failed",
        )
    }
    fn take(&mut self, id: NodeId, l: Location) -> Result<Built, Error> {
        self.pool
            .get_mut(id.index())
            .and_then(Option::take)
            .ok_or_else(|| self.error(l))
    }
    fn expr(&mut self, id: NodeId, l: Location) -> Result<ast::Expr, Error> {
        if let Built::Expr(e) = self.take(id, l)? {
            Ok(e)
        } else {
            Err(self.error(l))
        }
    }
    fn stmt(&mut self, id: NodeId, l: Location) -> Result<ast::Stmt, Error> {
        if let Built::Stmt(s) = self.take(id, l)? {
            Ok(s)
        } else {
            Err(self.error(l))
        }
    }
    fn block(&mut self, id: NodeId, l: Location) -> Result<ast::Block, Error> {
        if let Built::Block(b) = self.take(id, l)? {
            Ok(b)
        } else {
            Err(self.error(l))
        }
    }
    fn slot_name(&self, owner: FunctionId, id: SlotId, site: Option<Location>) -> ast::Name {
        let s = &self.d.functions[owner.index()].slots[id.index()];
        self.name(&s.name, site.unwrap_or(s.location))
    }
    fn parameters(&self, f: &Function) -> Vec<ast::Param> {
        f.parameters
            .iter()
            .map(|id| {
                let s = &f.slots[id.index()];
                ast::Param {
                    name: self.name(&s.name, s.location),
                    ty: ast::Type::Unit,
                }
            })
            .collect()
    }
    fn fields(
        &mut self,
        fields: &[Initializer],
        l: Location,
    ) -> Result<Vec<ast::FieldInitializer>, Error> {
        fields
            .iter()
            .map(|f| {
                Ok(ast::FieldInitializer {
                    name: self.name(&self.d.fields[f.field.index()].name, f.site),
                    value: self.expr(f.value, l)?,
                })
            })
            .collect()
    }
    fn expression(&mut self, n: &Node) -> Result<ast::Expr, Error> {
        let l = n.location;
        let kind = match &n.operation {
            Operation::Int { value } => ast::ExprKind::Int { value: *value },
            Operation::Bool { value } => ast::ExprKind::Bool { value: *value },
            Operation::Text { value } => ast::ExprKind::Text {
                value: value.clone(),
            },
            Operation::Load { slot, site } => ast::ExprKind::Name {
                name: self.slot_name(n.owner, *slot, Some(*site)),
            },
            Operation::List { elements } => ast::ExprKind::List {
                elements: elements
                    .iter()
                    .map(|e| self.expr(*e, l))
                    .collect::<Result<_, _>>()?,
            },
            Operation::Index { collection, index } => ast::ExprKind::Index {
                collection: Box::new(self.expr(*collection, l)?),
                index: Box::new(self.expr(*index, l)?),
            },
            Operation::Field {
                record,
                field,
                site,
            } => ast::ExprKind::Field {
                record: Box::new(self.expr(*record, l)?),
                name: self.name(&self.d.fields[field.index()].name, *site),
            },
            Operation::Unary { op, operand } => ast::ExprKind::Unary {
                op: *op,
                operand: Box::new(self.expr(*operand, l)?),
            },
            Operation::Binary { op, left, right } => ast::ExprKind::Binary {
                op: *op,
                left: Box::new(self.expr(*left, l)?),
                right: Box::new(self.expr(*right, l)?),
            },
            Operation::Propagate {
                operand, operator, ..
            } => ast::ExprKind::Propagate {
                operand: Box::new(self.expr(*operand, l)?),
                operator: self.span(*operator),
            },
            Operation::FunctionReference { function, site, .. } => {
                ast::ExprKind::FunctionReference {
                    callee: self.name(&self.d.functions[function.index()].runtime_name, *site),
                    qualifier: None,
                    type_arguments: Vec::new(),
                }
            }
            Operation::Closure { function, captures } => {
                let mut data = self.closures[function.index()]
                    .take()
                    .ok_or_else(|| self.error(l))?;
                data.captures = captures
                    .iter()
                    .map(|c| self.slot_name(n.owner, c.source, Some(c.site)))
                    .collect();
                ast::ExprKind::Closure {
                    data: Box::new(data),
                }
            }
            Operation::Construct {
                declaration,
                site,
                call_syntax: true,
                ..
            } => ast::ExprKind::Call {
                callee: self.name(
                    &self.d.declarations[declaration.index()].runtime_name,
                    *site,
                ),
                qualifier: None,
                type_arguments: Vec::new(),
                arguments: Vec::new(),
            },
            Operation::Construct {
                declaration,
                fields,
                site,
                ..
            } => ast::ExprKind::Construct {
                callee: self.name(
                    &self.d.declarations[declaration.index()].runtime_name,
                    *site,
                ),
                qualifier: None,
                type_arguments: Vec::new(),
                fields: self.fields(fields, l)?,
            },
            Operation::Variant {
                variant,
                fields,
                site,
                type_site,
            } => {
                let v = &self.d.variants[variant.index()];
                let d = &self.d.declarations[v.declaration.index()];
                ast::ExprKind::Variant {
                    enum_name: self.name(&d.runtime_name, *type_site),
                    variant: self.name(&v.name, *site),
                    qualifier: None,
                    type_arguments: Vec::new(),
                    fields: self.fields(fields, l)?,
                }
            }
            Operation::Call {
                target,
                arguments,
                site,
            } => {
                let callee = match target {
                    CallTarget::Function { function, .. } => {
                        self.name(&self.d.functions[function.index()].runtime_name, *site)
                    }
                    CallTarget::Intrinsic { intrinsic } => self.name(intrinsic.name(), *site),
                    CallTarget::Slot { slot } => self.slot_name(n.owner, *slot, Some(*site)),
                };
                ast::ExprKind::Call {
                    callee,
                    qualifier: None,
                    type_arguments: Vec::new(),
                    arguments: arguments
                        .iter()
                        .map(|a| self.expr(*a, l))
                        .collect::<Result<_, _>>()?,
                }
            }
            _ => return Err(self.error(l)),
        };
        Ok(ast::Expr {
            kind,
            span: self.span(l),
            depth: 0,
        })
    }
    fn statement(&mut self, n: &Node) -> Result<ast::Stmt, Error> {
        let l = n.location;
        let kind = match &n.operation {
            Operation::Bind { slot, value } => ast::StmtKind::Binding {
                name: self.slot_name(n.owner, *slot, None),
                mutable: self.d.functions[n.owner.index()].slots[slot.index()].mutable,
                annotation: None,
                value: self.expr(*value, l)?,
            },
            Operation::Assign {
                slot,
                path,
                value,
                site,
            } => {
                let path = path
                    .iter()
                    .map(|p| match p {
                        Projection::Index { index } => Ok(ast::Projection::Index {
                            index: self.expr(*index, l)?,
                        }),
                        Projection::Field { field, site } => Ok(ast::Projection::Field {
                            name: self.name(&self.d.fields[field.index()].name, *site),
                        }),
                    })
                    .collect::<Result<_, Error>>()?;
                ast::StmtKind::Assign {
                    name: self.slot_name(n.owner, *slot, Some(*site)),
                    path,
                    value: self.expr(*value, l)?,
                }
            }
            Operation::Scope { body } => ast::StmtKind::Block {
                body: self.block(*body, l)?,
            },
            Operation::If {
                condition,
                then_branch,
                else_branch,
            } => ast::StmtKind::If {
                condition: self.expr(*condition, l)?,
                then_branch: self.block(*then_branch, l)?,
                else_branch: else_branch
                    .map(|s| self.stmt(s, l).map(Box::new))
                    .transpose()?,
            },
            Operation::While { condition, body } => ast::StmtKind::While {
                condition: self.expr(*condition, l)?,
                body: self.block(*body, l)?,
            },
            Operation::For {
                slot,
                collection,
                body,
                site,
            } => ast::StmtKind::For {
                name: self.slot_name(n.owner, *slot, Some(*site)),
                collection: self.expr(*collection, l)?,
                body: self.block(*body, l)?,
            },
            Operation::Match { value, arms } => {
                let value = self.expr(*value, l)?;
                let arms = arms
                    .iter()
                    .map(|a| {
                        let v = &self.d.variants[a.variant.index()];
                        let d = &self.d.declarations[v.declaration.index()];
                        let pattern = ast::VariantPattern {
                            enum_name: self.name(&d.runtime_name, a.type_site),
                            qualifier: None,
                            variant: self.name(&v.name, a.variant_site),
                            fields: a
                                .bindings
                                .iter()
                                .map(|b| ast::PatternField {
                                    name: self
                                        .name(&self.d.fields[b.field.index()].name, b.field_site),
                                    binding: b.slot.map_or_else(
                                        || self.name("_", b.site),
                                        |slot| self.slot_name(n.owner, slot, Some(b.site)),
                                    ),
                                })
                                .collect(),
                        };
                        Ok(ast::MatchArm {
                            pattern,
                            body: self.block(a.body, l)?,
                            span: self.span(a.location),
                        })
                    })
                    .collect::<Result<_, Error>>()?;
                ast::StmtKind::Match { value, arms }
            }
            Operation::Using {
                slot,
                value,
                body,
                error,
                error_site,
                else_body,
                ..
            } => ast::StmtKind::Using {
                data: Box::new(ast::Using {
                    name: self.slot_name(n.owner, *slot, None),
                    value: self.expr(*value, l)?,
                    body: self.block(*body, l)?,
                    error: error.map_or_else(
                        || self.name("_", *error_site),
                        |s| self.slot_name(n.owner, s, Some(*error_site)),
                    ),
                    else_body: self.block(*else_body, l)?,
                }),
            },
            Operation::Break => ast::StmtKind::Break,
            Operation::Continue => ast::StmtKind::Continue,
            Operation::Return { value } => ast::StmtKind::Return {
                value: value.map(|v| self.expr(v, l)).transpose()?,
            },
            Operation::Discard { value } => ast::StmtKind::Expression {
                value: self.expr(*value, l)?,
            },
            _ => return Err(self.error(l)),
        };
        Ok(ast::Stmt {
            kind,
            span: self.span(l),
        })
    }
    fn body(&mut self, f: &Function) -> Result<ast::Block, Error> {
        for index in f.nodes.start..f.nodes.end {
            let n = &self.d.nodes[index as usize];
            let built = if let Operation::Block { statements, .. } = &n.operation {
                Built::Block(ast::Block {
                    statements: statements
                        .iter()
                        .map(|s| self.stmt(*s, n.location))
                        .collect::<Result<_, _>>()?,
                    span: self.span(n.location),
                })
            } else if n.operation.is_expression() {
                Built::Expr(self.expression(n)?)
            } else {
                Built::Stmt(self.statement(n)?)
            };
            self.pool[index as usize] = Some(built);
        }
        self.block(f.body, f.location)
    }
}
pub(super) fn raise(d: &Document) -> Result<Raised, Error> {
    let mut total = 0;
    let bases = d
        .sources
        .iter()
        .map(|s| {
            let base = total;
            total += s.text.len() + 1;
            base
        })
        .collect();
    let mut r = Raiser {
        d,
        bases,
        pool: std::iter::repeat_with(|| None)
            .take(d.nodes.len())
            .collect(),
        closures: std::iter::repeat_with(|| None)
            .take(d.functions.len())
            .collect(),
    };
    let mut functions: Vec<Option<ast::Function>> = std::iter::repeat_with(|| None)
        .take(d.functions.len())
        .collect();
    let mut script = None;
    for (index, f) in d.functions.iter().enumerate().rev() {
        let body = r.body(f)?;
        match f.kind {
            FunctionKind::Script => script = Some(body),
            FunctionKind::Named => {
                functions[index] = Some(ast::Function {
                    name: r.name(&f.runtime_name, f.location),
                    type_parameters: Vec::new(),
                    params: r.parameters(f),
                    result: ast::Type::Unit,
                    span: Span::new(r.span(f.location).start, body.span.end),
                    body,
                })
            }
            FunctionKind::Closure => {
                r.closures[index] = Some(ast::Closure {
                    keyword: r.span(f.location),
                    captures: Vec::new(),
                    params: r.parameters(f),
                    result: ast::Type::Unit,
                    body,
                })
            }
        }
    }
    if r.pool.iter().any(Option::is_some) || r.closures.iter().any(Option::is_some) {
        return Err(r.error(d.functions[d.script.index()].location));
    }
    let script = script.ok_or_else(|| r.error(d.functions[d.script.index()].location))?;
    let mut program = ast::Program {
        span: script.span,
        imports: Vec::new(),
        functions: functions.into_iter().flatten().collect(),
        records: Vec::new(),
        enums: Vec::new(),
        opaques: Vec::new(),
        resources: Vec::new(),
        statements: script.statements,
    };
    let fields = |ids: &[FieldId]| {
        ids.iter()
            .map(|id| {
                let f = &d.fields[id.index()];
                ast::RecordField {
                    name: r.name(&f.name, f.location),
                    ty: ast::Type::Unit,
                }
            })
            .collect()
    };
    for decl in &d.declarations {
        let name = r.name(&decl.runtime_name, decl.location);
        let span = name.span;
        match decl.kind {
            DeclarationKind::Record => program.records.push(ast::RecordDecl {
                name,
                type_parameters: Vec::new(),
                fields: fields(&decl.fields),
                span,
            }),
            DeclarationKind::Enum => program.enums.push(ast::EnumDecl {
                name,
                type_parameters: Vec::new(),
                variants: decl
                    .variants
                    .iter()
                    .map(|id| {
                        let v = &d.variants[id.index()];
                        let name = r.name(&v.name, v.location);
                        ast::VariantDecl {
                            span: name.span,
                            name,
                            fields: fields(&v.fields),
                        }
                    })
                    .collect(),
                span,
            }),
            DeclarationKind::Opaque => program.opaques.push(ast::OpaqueDecl { name, span }),
            DeclarationKind::Resource => program.resources.push(ast::OpaqueDecl { name, span }),
        }
    }
    Ok(Raised {
        program,
        bases: r.bases,
    })
}
