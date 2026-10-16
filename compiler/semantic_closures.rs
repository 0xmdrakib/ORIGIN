//! Explicit immutable capture checking, isolated from common recursive frames.
use super::*;

impl Checker<'_> {
    pub(super) fn closure_hint(&self, data: &Closure) -> Option<Type> {
        let resolve = |ty| {
            crate::types::resolve_in(ty, self.local, self.imports, &self.type_environment).ok()
        };
        Some(Type::Function {
            parameters: data
                .params
                .iter()
                .map(|p| resolve(&p.ty))
                .collect::<Option<_>>()?,
            result: Box::new(resolve(&data.result)?),
        })
    }
    pub(super) fn closure_expression(
        &mut self,
        data: &Closure,
        span: Span,
        outer: &Bindings,
        creator: &str,
    ) -> Result<Type, Diagnostic> {
        if self.closure_depth >= 16 {
            return Err(Diagnostic::new(
                "E0294",
                "closure nesting exceeds limit (16)",
                data.keyword,
            ));
        }
        let owner = crate::types::id(self.path, data.keyword.start);
        let mut locals = Bindings::new(&owner);
        let mut captured = BTreeSet::new();
        let mut captures = Vec::new();
        for name in &data.captures {
            let index = outer.get(&name.text).ok_or_else(|| {
                Diagnostic::new(
                    "E0292",
                    "capture must name a visible value binding",
                    name.span,
                )
            })?;
            let symbol = &self.model.symbols[index];
            if !captured.insert(symbol.id.clone()) {
                return Err(Diagnostic::new(
                    "E0292",
                    "duplicate closure capture",
                    name.span,
                ));
            }
            self.budget
                .charge_type(symbol.ty.as_ref().expect("captured value type"), name.span)?;
            let ty = symbol.ty.clone().expect("captured value type");
            if crate::types::contains_resource(&ty) {
                return Err(crate::types::resource_escape(name.span));
            }
            captures.push(Capture {
                symbol_id: symbol.id.clone(),
                span: name.span,
                ty,
                mode: "copy_immutable".into(),
            });
            self.reference(name, index, creator, outer, "capture");
            locals.insert(name.text.clone(), index);
        }
        let result = self.annotation(&data.result, &locals, &owner)?;
        let mut parameters = Vec::new();
        for param in &data.params {
            let ty = self.annotation(&param.ty, &locals, &owner)?;
            parameters.push(ty.clone());
            let index = self.declare(&param.name, SymbolKind::Parameter, &owner, ty, &locals)?;
            locals.insert(param.name.text.clone(), index);
        }
        let ty = Type::Function {
            parameters: parameters.clone(),
            result: Box::new(result.clone()),
        };
        if crate::types::contains_resource(&ty) {
            return Err(crate::types::resource_escape(data.keyword));
        }
        self.push_symbol(Symbol {
            id: owner.clone(),
            name: "<closure>".into(),
            kind: SymbolKind::Closure,
            scope: outer.scope().into(),
            declaration: data.keyword,
            ty: Some(result.clone()),
            parameters: Some(parameters),
            type_parameters: Vec::new(),
            mutable: false,
            entry_only: false,
            resource_finalizer: false,
            builtin: None,
        })?;
        self.model.scopes.push(Scope {
            id: owner.clone(),
            parent: Some(outer.scope().into()),
            owner: owner.clone(),
            span,
        });
        self.model.closures.push(ClosureDescriptor {
            symbol_id: owner.clone(),
            creator: creator.into(),
            keyword: data.keyword,
            body: data.body.span,
            captures,
        });
        let saved_captured = std::mem::replace(&mut self.captured, captured);
        let saved_return = self.return_type.replace(result.clone());
        let saved_propagation = self.propagation_context.take();
        let saved_initializer = self.resource_initializer.take();
        let saved_applications = std::mem::replace(
            &mut self.application_depth,
            std::rc::Rc::new(std::cell::Cell::new(0)),
        );
        self.closure_depth += 1;
        let checked = self.statements(
            &data.body.statements,
            &mut locals,
            &owner,
            Some(result.clone()),
            0,
        );
        self.closure_depth -= 1;
        self.application_depth = saved_applications;
        self.resource_initializer = saved_initializer;
        self.propagation_context = saved_propagation;
        self.return_type = saved_return;
        self.captured = saved_captured;
        if checked?.falls_through() && result != Type::Unit {
            return Err(Diagnostic::new(
                "E0202",
                format!("closure must return {result} on every fallthrough path"),
                data.keyword,
            ));
        }
        Ok(ty)
    }
}
