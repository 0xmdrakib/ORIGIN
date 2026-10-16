use super::*;
use std::collections::{BTreeMap, BTreeSet};
struct Check<'a> {
    d: &'a Document,
    root: Location,
}
impl Check<'_> {
    fn require(&self, ok: bool, l: Location, message: &str) -> Result<(), Error> {
        if ok {
            Ok(())
        } else {
            Err(failure(&self.d.sources, l, "E0700", message))
        }
    }
    fn location(&self, l: Location) -> Result<(), Error> {
        self.require(
            self.d.sources.get(l.source.index()).is_some_and(|s| {
                l.span.start <= l.span.end && s.text.get(l.span.start..l.span.end).is_some()
            }),
            l,
            "IR source range is invalid",
        )
    }
    fn token(&self, l: Location, text: &str) -> Result<(), Error> {
        self.location(l)?;
        self.require(
            &self.d.sources[l.source.index()].text[l.span.start..l.span.end] == text,
            l,
            "IR source token disagrees with resolved identity",
        )
    }
    fn ty(&self, id: TypeId) -> Result<&TypeNode, Error> {
        self.d.types.get(id.index()).ok_or_else(|| {
            failure(
                &self.d.sources,
                self.root,
                "E0700",
                "IR type ID is out of range",
            )
        })
    }
    fn slot(&self, owner: FunctionId, id: SlotId) -> Result<&Slot, Error> {
        self.d
            .functions
            .get(owner.index())
            .and_then(|f| f.slots.get(id.index()))
            .ok_or_else(|| {
                failure(
                    &self.d.sources,
                    self.root,
                    "E0700",
                    "IR local slot is out of range",
                )
            })
    }
    fn function(&self, id: FunctionId) -> Result<&Function, Error> {
        self.d.functions.get(id.index()).ok_or_else(|| {
            failure(
                &self.d.sources,
                self.root,
                "E0700",
                "IR function ID is out of range",
            )
        })
    }
    fn signature(&self, id: TypeId) -> Result<(&[TypeId], TypeId), Error> {
        if let TypeNode::Function { parameters, result } = self.ty(id)? {
            Ok((parameters, *result))
        } else {
            Err(failure(
                &self.d.sources,
                self.root,
                "E0700",
                "IR callable has no function signature",
            ))
        }
    }
    fn nominal(&self, id: TypeId) -> Result<(DeclarationId, &[TypeId]), Error> {
        if let TypeNode::Nominal {
            declaration,
            arguments,
        } = self.ty(id)?
        {
            Ok((*declaration, arguments))
        } else {
            Err(failure(
                &self.d.sources,
                self.root,
                "E0700",
                "IR value is not nominal",
            ))
        }
    }
    fn agree(
        &self,
        expected: TypeId,
        actual: TypeId,
        env: &BTreeMap<ParameterId, TypeId>,
    ) -> Result<bool, Error> {
        let mut work = vec![(expected, actual)];
        let mut fuel = 16_384;
        while let Some((a, b)) = work.pop() {
            if fuel == 0 {
                return Ok(false);
            }
            fuel -= 1;
            if a == b {
                continue;
            }
            match (self.ty(a)?, self.ty(b)?) {
                (TypeNode::Parameter { parameter }, _) if env.contains_key(parameter) => {
                    work.push((env[parameter], b))
                }
                (TypeNode::List { element: a }, TypeNode::List { element: b }) => {
                    work.push((*a, *b))
                }
                (
                    TypeNode::Function {
                        parameters: a,
                        result: ar,
                    },
                    TypeNode::Function {
                        parameters: b,
                        result: br,
                    },
                ) if a.len() == b.len() => {
                    work.extend(a.iter().copied().zip(b.iter().copied()));
                    work.push((*ar, *br));
                }
                (
                    TypeNode::Nominal {
                        declaration: a,
                        arguments: aa,
                    },
                    TypeNode::Nominal {
                        declaration: b,
                        arguments: ba,
                    },
                ) if a == b && aa.len() == ba.len() => {
                    work.extend(aa.iter().copied().zip(ba.iter().copied()))
                }
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
    fn exact(&self, expected: &crate::syntax::Type, actual: TypeId) -> Result<bool, Error> {
        use crate::syntax::Type as T;
        let mut work = vec![(expected, actual)];
        while let Some((a, b)) = work.pop() {
            match (a, self.ty(b)?) {
                (T::Int, TypeNode::Int)
                | (T::Bool, TypeNode::Bool)
                | (T::Text, TypeNode::Text)
                | (T::Unit, TypeNode::Unit) => {}
                (T::List(a), TypeNode::List { element: b }) => work.push((a, *b)),
                (
                    T::Function {
                        parameters: a,
                        result: ar,
                    },
                    TypeNode::Function {
                        parameters: b,
                        result: br,
                    },
                ) if a.len() == b.len() => {
                    work.extend(a.iter().zip(b.iter().copied()));
                    work.push((ar, *br));
                }
                (
                    T::Record { id, arguments, .. } | T::Enum { id, arguments, .. },
                    TypeNode::Nominal {
                        declaration,
                        arguments: b,
                    },
                ) if self.d.declarations[declaration.index()].symbol == *id
                    && arguments.len() == b.len() =>
                {
                    work.extend(arguments.iter().zip(b.iter().copied()))
                }
                (
                    T::Opaque { id, .. } | T::Resource { id, .. },
                    TypeNode::Nominal {
                        declaration,
                        arguments,
                    },
                ) if self.d.declarations[declaration.index()].symbol == *id
                    && arguments.is_empty() => {}
                (T::Parameter { id, .. }, TypeNode::Parameter { parameter })
                    if self.d.parameters[parameter.index()].symbol == *id => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
    fn rule(
        &self,
        rule: &crate::builtins::TypeRule,
        actual: TypeId,
        args: &[TypeId],
    ) -> Result<bool, Error> {
        use crate::builtins::TypeRule as R;
        Ok(match rule{
            R::Exact(t)=>self.exact(t,actual)?,R::Argument(i)=>args.get(*i).is_some_and(|id|*id==actual),
            R::Element(i)=>args.get(*i).is_some_and(|id|matches!(self.d.types[id.index()],TypeNode::List{element} if element==actual)),
            R::Return(i)=>args.get(*i).is_some_and(|id|matches!(self.d.types[id.index()],TypeNode::Function{result,..} if result==actual)),
            R::ListOf(inner)=>if let TypeNode::List{element}=self.ty(actual)?{self.rule(inner,*element,args)?}else{false},
            R::Callable{parameters,result}=>if let TypeNode::Function{parameters:a,result:r}=self.ty(actual)?{parameters.len()==a.len()&&parameters.iter().zip(a).all(|(p,a)|self.rule(p,*a,args).unwrap_or(false))&&self.rule(result,*r,args)?}else{false},
            R::Collection=>matches!(self.ty(actual)?,TypeNode::Text|TypeNode::List{..}),R::List=>matches!(self.ty(actual)?,TypeNode::List{..}),
            R::Printable=>!matches!(self.ty(actual)?,TypeNode::Function{..}|TypeNode::Parameter{..})&& !matches!(self.ty(actual)?,TypeNode::Nominal{declaration,..} if matches!(self.d.declarations[declaration.index()].kind,DeclarationKind::Opaque|DeclarationKind::Resource)),
        })
    }
    fn field_value(&self, field: FieldId, base: TypeId, actual: TypeId) -> Result<bool, Error> {
        let Some(field) = self.d.fields.get(field.index()) else {
            return Ok(false);
        };
        let (decl, args) = self.nominal(base)?;
        let owner = match field.owner {
            FieldOwner::Record(d) => d,
            FieldOwner::Variant(v) => self.d.variants[v.index()].declaration,
        };
        if owner != decl {
            return Ok(false);
        }
        let env = self.d.declarations[decl.index()]
            .parameters
            .iter()
            .copied()
            .zip(args.iter().copied())
            .collect();
        self.agree(field.ty, actual, &env)
    }
}
#[derive(Clone, Copy)]
enum Category {
    Expr,
    Stmt,
    Block,
}
fn operands(op: &Operation) -> Vec<(NodeId, Category)> {
    use Category::*;
    match op {
        Operation::List { elements } => elements.iter().map(|e| (*e, Expr)).collect(),
        Operation::Index { collection, index } => vec![(*collection, Expr), (*index, Expr)],
        Operation::Field { record, .. } => vec![(*record, Expr)],
        Operation::Unary { operand, .. } | Operation::Propagate { operand, .. } => {
            vec![(*operand, Expr)]
        }
        Operation::Binary { left, right, .. } => vec![(*left, Expr), (*right, Expr)],
        Operation::Construct { fields, .. } | Operation::Variant { fields, .. } => {
            fields.iter().map(|f| (f.value, Expr)).collect()
        }
        Operation::Call { arguments, .. } => arguments.iter().map(|a| (*a, Expr)).collect(),
        Operation::Bind { value, .. }
        | Operation::Discard { value }
        | Operation::Return { value: Some(value) } => vec![(*value, Expr)],
        Operation::Assign { path, value, .. } => path
            .iter()
            .filter_map(|p| {
                if let Projection::Index { index } = p {
                    Some((*index, Expr))
                } else {
                    None
                }
            })
            .chain([(*value, Expr)])
            .collect(),
        Operation::Block { statements, .. } => statements.iter().map(|s| (*s, Stmt)).collect(),
        Operation::Scope { body } => vec![(*body, Block)],
        Operation::If {
            condition,
            then_branch,
            else_branch,
        } => vec![(*condition, Expr), (*then_branch, Block)]
            .into_iter()
            .chain(else_branch.map(|s| (s, Stmt)))
            .collect(),
        Operation::While { condition, body } => vec![(*condition, Expr), (*body, Block)],
        Operation::For {
            collection, body, ..
        } => vec![(*collection, Expr), (*body, Block)],
        Operation::Match { value, arms } => std::iter::once((*value, Expr))
            .chain(arms.iter().map(|a| (a.body, Block)))
            .collect(),
        Operation::Using {
            value,
            body,
            else_body,
            ..
        } => vec![(*value, Expr), (*body, Block), (*else_body, Block)],
        _ => Vec::new(),
    }
}
pub(super) fn validate(d: &Document) -> Result<(), Error> {
    let root = d.functions.get(d.script.index()).map_or(
        Location {
            source: d.entry,
            span: Span::new(0, 0),
        },
        |f| f.location,
    );
    let c = Check { d, root };
    c.require(
        d.schema_version == crate::protocol::IR_SCHEMA,
        root,
        "IR revision mismatch",
    )?;
    c.require(
        !d.sources.is_empty() && d.sources.len() <= 64 && d.entry.index() < d.sources.len(),
        root,
        "IR source table is invalid",
    )?;
    let mut paths = BTreeSet::new();
    let mut bytes = 0;
    for source in &d.sources {
        bytes += source.text.len();
        c.require(
            source.text.len() <= 1_048_576 && paths.insert(&source.path),
            root,
            "IR source size/identity is invalid",
        )?;
        if let Some(module) = crate::stdlib::module(&source.path) {
            c.require(
                source.read_only && source.text == module.source,
                root,
                "IR sealed source was changed",
            )?;
        } else {
            c.require(
                !source.read_only
                    && (d.context == Context::Standalone
                        || analysis::module_path(&source.path).is_ok()),
                root,
                "IR file source identity is invalid",
            )?;
        }
    }
    c.require(
        bytes <= 4 * 1_048_576
            && (d.context != Context::Standalone
                || (d.sources.len() == 1 && d.sources[0].path == "<source>")),
        root,
        "IR context/source budget mismatch",
    )?;
    let script = c.function(d.script)?;
    c.require(
        script.kind == FunctionKind::Script && script.location.source == d.entry,
        root,
        "IR script identity is invalid",
    )?;
    let units = d.parameters.len()
        + d.declarations.len()
        + d.fields.len()
        + d.variants.len()
        + d.functions.len()
        + d.nodes.len()
        + d.functions.iter().map(|f| f.slots.len()).sum::<usize>();
    c.require(
        units <= d.limits.nodes as usize
            && d.types.len() <= d.limits.types as usize
            && d.stats.metadata_units as usize == units
            && d.stats.nodes as usize == d.nodes.len()
            && d.stats.types as usize == d.types.len()
            && d.stats.functions as usize == d.functions.len()
            && d.stats.slots as usize == d.functions.iter().map(|f| f.slots.len()).sum::<usize>(),
        root,
        "IR counters/limits disagree with tables",
    )?;
    c.require(
        d.analysis_budget.identity_units <= d.analysis_budget.limits.identity_units
            && d.analysis_budget.type_bytes <= d.analysis_budget.limits.type_bytes,
        root,
        "IR checked analysis budget is invalid",
    )?;
    let mut type_keys = BTreeSet::new();
    for (index, ty) in d.types.iter().enumerate() {
        c.require(type_keys.insert(ty), root, "IR type table is not interned")?;
        let children: Vec<_> = match ty {
            TypeNode::List { element } => vec![*element],
            TypeNode::Function { parameters, result } => {
                parameters.iter().copied().chain([*result]).collect()
            }
            TypeNode::Nominal {
                declaration,
                arguments,
            } => {
                let decl = d.declarations.get(declaration.index()).ok_or_else(|| {
                    failure(&d.sources, root, "E0700", "IR nominal ID is out of range")
                })?;
                c.require(
                    arguments.len() == decl.parameters.len(),
                    root,
                    "IR nominal arity mismatch",
                )?;
                arguments.clone()
            }
            TypeNode::Parameter { parameter } => {
                c.require(
                    parameter.index() < d.parameters.len(),
                    root,
                    "IR parameter ID is out of range",
                )?;
                Vec::new()
            }
            _ => Vec::new(),
        };
        c.require(
            children.iter().all(|child| child.index() < index),
            root,
            "IR type edges must precede their parent",
        )?;
    }
    let mut symbols = BTreeSet::new();
    let mut field_counts = vec![0; d.fields.len()];
    let mut variant_counts = vec![0; d.variants.len()];
    let mut parameter_counts = vec![0; d.parameters.len()];
    for (index, decl) in d.declarations.iter().enumerate() {
        c.location(decl.location)?;
        let runtime = if d.context == Context::Project {
            format!(
                "{}#{}",
                d.sources[decl.location.source.index()].path,
                decl.name
            )
        } else {
            decl.name.clone()
        };
        c.require(
            decl.runtime_name == runtime,
            decl.location,
            "IR nominal runtime identity mismatch",
        )?;

        c.token(decl.location, &decl.name)?;
        c.require(
            symbols.insert(&decl.symbol),
            decl.location,
            "IR duplicate declaration symbol",
        )?;
        for (position, parameter) in decl.parameters.iter().enumerate() {
            let p = d.parameters.get(parameter.index()).ok_or_else(|| {
                failure(
                    &d.sources,
                    root,
                    "E0700",
                    "IR declaration parameter is out of range",
                )
            })?;
            c.require(
                p.owner == decl.symbol && p.index as usize == position,
                p.location,
                "IR parameter owner mismatch",
            )?;
            parameter_counts[parameter.index()] += 1;
        }
        for field in &decl.fields {
            let f = d.fields.get(field.index()).ok_or_else(|| {
                failure(
                    &d.sources,
                    root,
                    "E0700",
                    "IR declaration field is out of range",
                )
            })?;
            c.require(
                decl.kind == DeclarationKind::Record
                    && f.owner == FieldOwner::Record(DeclarationId(index as u32)),
                f.location,
                "IR field owner mismatch",
            )?;
            field_counts[field.index()] += 1;
        }
        for variant in &decl.variants {
            let v = d
                .variants
                .get(variant.index())
                .ok_or_else(|| failure(&d.sources, root, "E0700", "IR variant is out of range"))?;
            c.require(
                decl.kind == DeclarationKind::Enum && v.declaration == DeclarationId(index as u32),
                v.location,
                "IR variant owner mismatch",
            )?;
            variant_counts[variant.index()] += 1;
        }
    }
    for (index, v) in d.variants.iter().enumerate() {
        c.token(v.location, &v.name)?;
        c.require(
            symbols.insert(&v.symbol),
            v.location,
            "IR duplicate variant symbol",
        )?;
        for field in &v.fields {
            let f = d.fields.get(field.index()).ok_or_else(|| {
                failure(
                    &d.sources,
                    root,
                    "E0700",
                    "IR variant field is out of range",
                )
            })?;
            c.require(
                f.owner == FieldOwner::Variant(VariantId(index as u32)),
                f.location,
                "IR payload owner mismatch",
            )?;
            field_counts[field.index()] += 1;
        }
    }
    for f in &d.fields {
        c.token(f.location, &f.name)?;
        c.ty(f.ty)?;
        c.require(
            symbols.insert(&f.symbol),
            f.location,
            "IR duplicate field symbol",
        )?;
    }
    let mut next = 0;
    let mut scripts = 0;
    let mut initialized: Vec<Vec<usize>> = Vec::new();
    let mut cleaned: Vec<Vec<usize>> = Vec::new();
    for (index, f) in d.functions.iter().enumerate() {
        c.location(f.location)?;
        c.require(
            symbols.insert(&f.symbol),
            f.location,
            "IR duplicate function symbol",
        )?;
        c.require(
            f.nodes.start as usize == next
                && f.nodes.start < f.nodes.end
                && f.nodes.end as usize <= d.nodes.len()
                && f.body.0.checked_add(1) == Some(f.nodes.end),
            f.location,
            "IR function node range is invalid",
        )?;
        next = f.nodes.end as usize;
        let (params, _) = c.signature(f.signature)?;
        c.require(
            params.len() == f.parameters.len(),
            f.location,
            "IR signature/slot arity mismatch",
        )?;
        let mut init = vec![0; f.slots.len()];
        let mut names = BTreeSet::new();
        for (slot, ty) in f.parameters.iter().zip(params) {
            let s = c.slot(FunctionId(index as u32), *slot)?;
            c.require(
                s.kind == SlotKind::Parameter && s.ty == *ty,
                s.location,
                "IR parameter slot mismatch",
            )?;
            init[slot.index()] += 1;
        }
        for slot in &f.captures {
            let s = c.slot(FunctionId(index as u32), *slot)?;
            c.require(
                s.kind == SlotKind::Capture && !s.mutable,
                s.location,
                "IR capture slot is not immutable",
            )?;
            init[slot.index()] += 1;
        }
        for s in &f.slots {
            c.token(s.location, &s.name)?;
            c.ty(s.ty)?;
            c.require(
                s.location.source == f.location.source && names.insert(&s.symbol),
                s.location,
                "IR duplicate/cross-source frame binding",
            )?;
        }
        match f.kind {
            FunctionKind::Script => {
                scripts += 1;
                c.require(
                    index == d.script.index()
                        && f.creator.is_none()
                        && f.generic_parameters.is_empty()
                        && f.parameters.is_empty()
                        && f.captures.is_empty(),
                    f.location,
                    "IR script frame is invalid",
                )?;
            }
            FunctionKind::Named => {
                c.token(f.location, &f.name)?;
                let runtime = if d.context == Context::Project {
                    format!("{}#{}", d.sources[f.location.source.index()].path, f.name)
                } else {
                    f.name.clone()
                };
                c.require(
                    f.runtime_name == runtime,
                    f.location,
                    "IR function runtime identity mismatch",
                )?;
                c.require(
                    f.creator.is_none() && f.captures.is_empty(),
                    f.location,
                    "IR named function captures values",
                )?;
                for (position, p) in f.generic_parameters.iter().enumerate() {
                    let pdef = d.parameters.get(p.index()).ok_or_else(|| {
                        failure(
                            &d.sources,
                            root,
                            "E0700",
                            "IR function parameter is out of range",
                        )
                    })?;
                    c.require(
                        pdef.owner == f.symbol && pdef.index as usize == position,
                        pdef.location,
                        "IR generic parameter order mismatch",
                    )?;
                    parameter_counts[p.index()] += 1;
                }
            }
            FunctionKind::Closure => {
                let creator = f.creator.ok_or_else(|| {
                    failure(&d.sources, root, "E0700", "IR closure creator is absent")
                })?;
                let parent = c.function(creator)?;
                c.token(f.location, "fn")?;
                c.require(
                    creator.index() < index
                        && parent.location.source == f.location.source
                        && parent.generic_parameters == f.generic_parameters,
                    f.location,
                    "IR closure environment mismatch",
                )?;
            }
        }
        initialized.push(init);
        cleaned.push(vec![0; f.slots.len()]);
    }
    c.require(
        scripts == 1
            && next == d.nodes.len()
            && field_counts.iter().all(|n| *n == 1)
            && variant_counts.iter().all(|n| *n == 1)
            && parameter_counts.iter().all(|n| *n == 1),
        root,
        "IR header tables contain orphaned/duplicate members",
    )?;
    for p in &d.parameters {
        c.token(p.location, &p.name)?;
        c.require(
            symbols.insert(&p.symbol),
            p.location,
            "IR duplicate rigid parameter symbol",
        )?;
    }
    let mut incoming = vec![0; d.nodes.len()];
    let mut closures = vec![0; d.functions.len()];
    for (index, n) in d.nodes.iter().enumerate() {
        c.location(n.location)?;
        c.ty(n.ty)?;
        let f = c.function(n.owner)?;
        c.require(
            n.location.source == f.location.source
                && index >= f.nodes.start as usize
                && index < (f.nodes.end as usize),
            n.location,
            "IR node escaped its function",
        )?;
        for (child, category) in operands(&n.operation) {
            c.require(
                child.index() < index,
                n.location,
                "IR operand does not precede its parent",
            )?;
            let child_node = &d.nodes[child.index()];
            c.require(
                child_node.owner == n.owner
                    && match category {
                        Category::Expr => child_node.operation.is_expression(),
                        Category::Block => matches!(child_node.operation, Operation::Block { .. }),
                        Category::Stmt => {
                            !child_node.operation.is_expression()
                                && !matches!(child_node.operation, Operation::Block { .. })
                        }
                    },
                n.location,
                "IR operand category/owner mismatch",
            )?;
            incoming[child.index()] += 1;
            c.require(
                incoming[child.index()] == 1,
                n.location,
                "IR source operation has multiple parents",
            )?;
        }
        if !n.operation.is_expression() {
            c.require(
                matches!(c.ty(n.ty)?, TypeNode::Unit),
                n.location,
                "IR statement/block must have Unit type",
            )?;
        }
        validate_operation(&c, n, &mut initialized, &mut cleaned, &mut closures)?;
    }
    for (index, f) in d.functions.iter().enumerate() {
        c.require(
            matches!(d.nodes[f.body.index()].operation, Operation::Block { .. })
                && incoming[f.body.index()] == 0,
            f.location,
            "IR function root is invalid",
        )?;
        incoming[f.body.index()] = 1;
        c.require(
            initialized[index].iter().all(|n| *n == 1),
            f.location,
            "IR frame slot has no unique initializer",
        )?;
        for (slot, s) in f.slots.iter().enumerate() {
            c.require(
                cleaned[index][slot]
                    == usize::from(!matches!(s.kind, SlotKind::Capture | SlotKind::Parameter)),
                s.location,
                "IR lexical cleanup slot mismatch",
            )?;
        }
        c.require(
            closures[index] == usize::from(f.kind == FunctionKind::Closure),
            f.location,
            "IR closure code has no unique creation site",
        )?;
    }
    c.require(
        incoming.iter().all(|n| *n == 1),
        root,
        "IR operation table has unreachable rows",
    )?;
    Ok(())
}

fn validate_operation(
    c: &Check<'_>,
    n: &Node,
    init: &mut [Vec<usize>],
    clean: &mut [Vec<usize>],
    closures: &mut [usize],
) -> Result<(), Error> {
    let d = c.d;
    let l = n.location;
    let f = c.function(n.owner)?;
    let node_ty = |id: NodeId| d.nodes[id.index()].ty;
    let same = |ty| c.require(n.ty == ty, l, "IR result type mismatch");
    let boolean = |id| {
        c.require(
            matches!(c.ty(node_ty(id))?, TypeNode::Bool),
            l,
            "IR condition must be Bool",
        )
    };
    match &n.operation {
        Operation::Int { .. } => c.require(
            matches!(c.ty(n.ty)?, TypeNode::Int),
            l,
            "IR Int literal type mismatch",
        )?,
        Operation::Bool { .. } => c.require(
            matches!(c.ty(n.ty)?, TypeNode::Bool),
            l,
            "IR Bool literal type mismatch",
        )?,
        Operation::Text { .. } => c.require(
            matches!(c.ty(n.ty)?, TypeNode::Text),
            l,
            "IR Text literal type mismatch",
        )?,
        Operation::Load { slot, site } => {
            let s = c.slot(n.owner, *slot)?;
            c.token(*site, &s.name)?;
            same(s.ty)?;
        }
        Operation::List { elements } => {
            let TypeNode::List { element } = c.ty(n.ty)? else {
                return c.require(false, l, "IR list result type mismatch");
            };
            c.require(
                elements.iter().all(|e| node_ty(*e) == *element),
                l,
                "IR list element type mismatch",
            )?;
        }
        Operation::Index { collection, index } => {
            c.require(
                matches!(c.ty(node_ty(*index))?, TypeNode::Int),
                l,
                "IR index is not Int",
            )?;
            c.require(
                match c.ty(node_ty(*collection))? {
                    TypeNode::List { element } => *element == n.ty,
                    TypeNode::Text => matches!(c.ty(n.ty)?, TypeNode::Text),
                    _ => false,
                },
                l,
                "IR indexed result type mismatch",
            )?;
        }
        Operation::Field {
            record,
            field,
            site,
        } => {
            let def = d
                .fields
                .get(field.index())
                .ok_or_else(|| failure(&d.sources, l, "E0700", "IR field ID is invalid"))?;
            c.token(*site, &def.name)?;
            c.require(
                c.field_value(*field, node_ty(*record), n.ty)?,
                l,
                "IR selected field type mismatch",
            )?;
        }
        Operation::FunctionReference {
            function,
            type_arguments,
            site,
        } => {
            let target = c.function(*function)?;
            c.token(*site, &target.name)?;
            c.require(
                target.kind == FunctionKind::Named
                    && !target.entry_only
                    && !target.resource_finalizer
                    && target.generic_parameters.len() == type_arguments.len(),
                l,
                "IR invalid function value target",
            )?;
            for ty in type_arguments {
                c.ty(*ty)?;
            }
            let env = target
                .generic_parameters
                .iter()
                .copied()
                .zip(type_arguments.iter().copied())
                .collect();
            c.require(
                c.agree(target.signature, n.ty, &env)?,
                l,
                "IR function value instance mismatch",
            )?;
        }
        Operation::Closure { function, captures } => {
            let target = c.function(*function)?;
            c.require(
                target.kind == FunctionKind::Closure
                    && target.creator == Some(n.owner)
                    && captures.len() == target.captures.len()
                    && n.ty == target.signature,
                l,
                "IR closure target mismatch",
            )?;
            closures[function.index()] += 1;
            for (capture, slot) in captures.iter().zip(&target.captures) {
                let a = c.slot(n.owner, capture.source)?;
                let b = c.slot(*function, capture.target)?;
                c.token(capture.site, &a.name)?;
                c.require(
                    capture.target == *slot && a.symbol == b.symbol && a.ty == b.ty,
                    l,
                    "IR capture binding mismatch",
                )?;
            }
        }
        Operation::Construct {
            declaration,
            fields,
            site,
            call_syntax,
        } => {
            let decl = d
                .declarations
                .get(declaration.index())
                .ok_or_else(|| failure(&d.sources, l, "E0700", "IR constructor ID is invalid"))?;
            c.token(*site, &decl.name)?;
            c.require(
                decl.kind == DeclarationKind::Record
                    && c.nominal(n.ty)?.0 == *declaration
                    && (!call_syntax || fields.is_empty()),
                l,
                "IR constructor type mismatch",
            )?;
            validate_fields(c, n, fields, &decl.fields)?;
        }
        Operation::Variant {
            variant,
            fields,
            site,
            type_site,
        } => {
            let v = d
                .variants
                .get(variant.index())
                .ok_or_else(|| failure(&d.sources, l, "E0700", "IR selected variant is invalid"))?;
            c.token(*site, &v.name)?;
            c.token(*type_site, &d.declarations[v.declaration.index()].name)?;
            c.require(
                c.nominal(n.ty)?.0 == v.declaration,
                l,
                "IR variant type mismatch",
            )?;
            validate_fields(c, n, fields, &v.fields)?;
        }
        Operation::Call {
            target,
            arguments,
            site,
        } => {
            let args: Vec<_> = arguments.iter().map(|id| node_ty(*id)).collect();
            match target {
                CallTarget::Intrinsic { intrinsic } => {
                    c.token(*site, intrinsic.name())?;
                    c.require(
                        intrinsic
                            .private_module()
                            .is_none_or(|m| m == d.sources[l.source.index()].path),
                        l,
                        "IR private intrinsic escaped its module",
                    )?;
                    let contract = intrinsic.contract();
                    c.require(
                        contract.parameters.len() == args.len(),
                        l,
                        "IR intrinsic arity mismatch",
                    )?;
                    for (rule, ty) in contract.parameters.iter().zip(&args) {
                        c.require(
                            c.rule(rule, *ty, &args)?,
                            l,
                            "IR intrinsic argument type mismatch",
                        )?;
                    }
                    c.require(
                        c.rule(&contract.result, n.ty, &args)?,
                        l,
                        "IR intrinsic result type mismatch",
                    )?;
                }
                CallTarget::Function {
                    function,
                    type_arguments,
                } => {
                    let target = c.function(*function)?;
                    c.token(*site, &target.name)?;
                    c.require(
                        target.kind == FunctionKind::Named
                            && target.generic_parameters.len() == type_arguments.len(),
                        l,
                        "IR direct function target mismatch",
                    )?;
                    for ty in type_arguments {
                        c.ty(*ty)?;
                    }
                    let env = target
                        .generic_parameters
                        .iter()
                        .copied()
                        .zip(type_arguments.iter().copied())
                        .collect();
                    let (parameters, result) = c.signature(target.signature)?;
                    c.require(
                        parameters.len() == args.len(),
                        l,
                        "IR direct call arity mismatch",
                    )?;
                    for (a, b) in parameters.iter().zip(args) {
                        c.require(c.agree(*a, b, &env)?, l, "IR direct call argument mismatch")?;
                    }
                    c.require(
                        c.agree(result, n.ty, &env)?,
                        l,
                        "IR direct call result mismatch",
                    )?;
                    c.require(
                        !target.entry_only || f.kind == FunctionKind::Script,
                        l,
                        "IR authority bootstrap delegated",
                    )?;
                }
                CallTarget::Slot { slot } => {
                    let s = c.slot(n.owner, *slot)?;
                    c.token(*site, &s.name)?;
                    let (parameters, result) = c.signature(s.ty)?;
                    c.require(
                        parameters == args && result == n.ty,
                        l,
                        "IR indirect call signature mismatch",
                    )?;
                }
            }
        }
        Operation::Bind { slot, value } => {
            let s = c.slot(n.owner, *slot)?;
            c.require(
                s.kind == SlotKind::Local && s.ty == node_ty(*value),
                l,
                "IR local initializer mismatch",
            )?;
            init[n.owner.index()][slot.index()] += 1;
        }
        Operation::Assign {
            slot,
            path,
            value,
            site,
        } => {
            let s = c.slot(n.owner, *slot)?;
            c.token(*site, &s.name)?;
            c.require(s.mutable, l, "IR store targets immutable binding")?;
            if path.is_empty() {
                c.require(s.ty == node_ty(*value), l, "IR store value type mismatch")?;
            }
            for p in path {
                match p {
                    Projection::Index { index } => c.require(
                        matches!(c.ty(node_ty(*index))?, TypeNode::Int),
                        l,
                        "IR store index is not Int",
                    )?,
                    Projection::Field { field, site } => {
                        let def = d.fields.get(field.index()).ok_or_else(|| {
                            failure(&d.sources, l, "E0700", "IR store field ID is invalid")
                        })?;
                        c.token(*site, &def.name)?;
                    }
                }
            }
        }
        Operation::Block { locals, .. } => {
            for slot in locals {
                let s = c.slot(n.owner, *slot)?;
                c.require(
                    !matches!(s.kind, SlotKind::Parameter | SlotKind::Capture),
                    l,
                    "IR lexical block clears a frame input",
                )?;
                clean[n.owner.index()][slot.index()] += 1;
            }
        }
        Operation::If { condition, .. } | Operation::While { condition, .. } => {
            boolean(*condition)?
        }
        Operation::For {
            slot,
            collection,
            body,
            site,
        } => {
            let s = c.slot(n.owner, *slot)?;
            c.token(*site, &s.name)?;
            let element = match c.ty(node_ty(*collection))? {
                TypeNode::List { element } => *element,
                TypeNode::Text => node_ty(*collection),
                _ => {
                    return Err(failure(
                        &d.sources,
                        l,
                        "E0700",
                        "IR for collection is not iterable",
                    ));
                }
            };
            c.require(
                s.kind == SlotKind::Iteration && !s.mutable && s.ty == element,
                l,
                "IR for binding/type mismatch",
            )?;
            init[n.owner.index()][slot.index()] += 1;
            c.require(matches!(&d.nodes[body.index()].operation,Operation::Block{locals,..} if locals.contains(slot)),l,"IR for body does not clear iteration binding")?;
        }
        Operation::Match { value, arms } => {
            let (decl, _) = c.nominal(node_ty(*value))?;
            c.require(
                d.declarations[decl.index()].kind == DeclarationKind::Enum,
                l,
                "IR match target is not enum",
            )?;
            let mut selected = BTreeSet::new();
            for arm in arms {
                let v = d.variants.get(arm.variant.index()).ok_or_else(|| {
                    failure(&d.sources, l, "E0700", "IR match variant ID is invalid")
                })?;
                c.token(arm.type_site, &d.declarations[decl.index()].name)?;
                c.token(arm.variant_site, &v.name)?;
                c.location(arm.location)?;
                c.require(
                    v.declaration == decl && selected.insert(arm.variant),
                    l,
                    "IR match arm owner/coverage mismatch",
                )?;
                for b in &arm.bindings {
                    let field = d.fields.get(b.field.index()).ok_or_else(|| {
                        failure(&d.sources, l, "E0700", "IR pattern field is invalid")
                    })?;
                    c.token(b.field_site, &field.name)?;
                    c.require(
                        field.owner == FieldOwner::Variant(arm.variant),
                        l,
                        "IR pattern payload owner mismatch",
                    )?;
                    if let Some(slot) = b.slot {
                        let s = c.slot(n.owner, slot)?;
                        c.token(b.site, &s.name)?;
                        c.require(
                            s.kind == SlotKind::Pattern
                                && c.field_value(b.field, node_ty(*value), s.ty)?,
                            l,
                            "IR payload binding type mismatch",
                        )?;
                        init[n.owner.index()][slot.index()] += 1;
                    } else {
                        c.token(b.site, "_")?;
                    }
                }
            }
            c.require(
                selected
                    == d.declarations[decl.index()]
                        .variants
                        .iter()
                        .copied()
                        .collect(),
                l,
                "IR match is not exhaustive",
            )?;
        }
        Operation::Using {
            slot,
            value,
            error,
            error_site,
            protocol,
            ..
        } => {
            let s = c.slot(n.owner, *slot)?;
            c.require(
                s.kind == SlotKind::Resource && c.exact(&protocol.resource_type(), s.ty)?,
                l,
                "IR using slot is not resource",
            )?;
            let opened =
                crate::stdlib::fs_type(if *protocol == crate::stdlib::ResourceProtocol::Read {
                    "ReadOpenResult"
                } else {
                    "WriteOpenResult"
                });
            c.require(
                c.exact(&opened, node_ty(*value))?,
                l,
                "IR using initializer mismatch",
            )?;
            init[n.owner.index()][slot.index()] += 1;
            if let Some(slot) = error {
                let s = c.slot(n.owner, *slot)?;
                c.token(*error_site, &s.name)?;
                c.require(
                    s.kind == SlotKind::Pattern && c.exact(&protocol.error_type(), s.ty)?,
                    l,
                    "IR using error binding mismatch",
                )?;
                init[n.owner.index()][slot.index()] += 1;
            } else {
                c.token(*error_site, "_")?;
            }
        }
        Operation::Return { value } => {
            c.require(
                f.kind != FunctionKind::Script,
                l,
                "IR return escapes script",
            )?;
            let (_, result) = c.signature(f.signature)?;
            if let Some(value) = value {
                c.require(result == node_ty(*value), l, "IR returned type mismatch")?;
            } else {
                c.require(
                    matches!(c.ty(result)?, TypeNode::Unit),
                    l,
                    "IR bare return is not Unit",
                )?;
            }
        }
        Operation::Propagate {
            operand,
            operator,
            return_type,
        } => {
            c.token(*operator, "?")?;
            let (a, args) = c.nominal(node_ty(*operand))?;
            let (b, returns) = c.nominal(*return_type)?;
            c.require(
                a == b
                    && d.declarations[a.index()].symbol == crate::stdlib::result_id()
                    && args.len() == 2
                    && returns.len() == 2
                    && args[0] == n.ty
                    && args[1] == returns[1]
                    && c.signature(f.signature)?.1 == *return_type,
                l,
                "IR propagation context mismatch",
            )?;
        }
        Operation::Unary { op, operand } => {
            same(node_ty(*operand))?;
            c.require(
                matches!(
                    (op, c.ty(n.ty)?),
                    (UnaryOp::Negate, TypeNode::Int) | (UnaryOp::Not, TypeNode::Bool)
                ),
                l,
                "IR unary operand mismatch",
            )?;
        }
        Operation::Binary { op, left, right } => {
            let a = node_ty(*left);
            c.require(a == node_ty(*right), l, "IR binary operand type mismatch")?;
            match op {
                BinaryOp::And | BinaryOp::Or => {
                    boolean(*left)?;
                    c.require(
                        matches!(c.ty(n.ty)?, TypeNode::Bool),
                        l,
                        "IR Boolean result mismatch",
                    )?;
                }
                BinaryOp::Equal | BinaryOp::NotEqual => c.require(
                    matches!(c.ty(n.ty)?, TypeNode::Bool),
                    l,
                    "IR equality result mismatch",
                )?,
                BinaryOp::Less
                | BinaryOp::LessEqual
                | BinaryOp::Greater
                | BinaryOp::GreaterEqual => c.require(
                    matches!(c.ty(a)?, TypeNode::Int) && matches!(c.ty(n.ty)?, TypeNode::Bool),
                    l,
                    "IR comparison type mismatch",
                )?,
                BinaryOp::Add => {
                    same(a)?;
                    c.require(
                        matches!(
                            c.ty(a)?,
                            TypeNode::Int | TypeNode::Text | TypeNode::List { .. }
                        ),
                        l,
                        "IR add type mismatch",
                    )?;
                }
                _ => {
                    same(a)?;
                    c.require(
                        matches!(c.ty(a)?, TypeNode::Int),
                        l,
                        "IR arithmetic type mismatch",
                    )?;
                }
            }
        }
        Operation::Scope { .. }
        | Operation::Break
        | Operation::Continue
        | Operation::Discard { .. } => {}
    }
    Ok(())
}
fn validate_fields(
    c: &Check<'_>,
    n: &Node,
    fields: &[Initializer],
    expected: &[FieldId],
) -> Result<(), Error> {
    let mut actual = BTreeSet::new();
    for field in fields {
        let def = c.d.fields.get(field.field.index()).ok_or_else(|| {
            failure(
                &c.d.sources,
                n.location,
                "E0700",
                "IR initializer field is invalid",
            )
        })?;
        c.token(field.site, &def.name)?;
        c.require(
            actual.insert(field.field)
                && c.field_value(field.field, n.ty, c.d.nodes[field.value.index()].ty)?,
            n.location,
            "IR initializer field/type mismatch",
        )?;
    }
    c.require(
        actual == expected.iter().copied().collect(),
        n.location,
        "IR constructor field coverage mismatch",
    )
}
