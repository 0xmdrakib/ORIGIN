//! Program-borrowed closure code and bounded immutable capture snapshots.
use super::*;

impl<'p> Runtime<'p> {
    pub(super) fn closure_value(
        &mut self,
        data: &'p Closure,
        span: Span,
        locals: &Locals,
    ) -> Result<Value, Signal> {
        let mut weight = 32usize;
        let mut depth = 1;
        for name in &data.captures {
            let value = locals.get(&name.text).ok_or_else(|| invariant(name.span))?;
            weight = weight
                .checked_add(name.text.len() + value.weight())
                .ok_or_else(|| invariant(span))?;
            depth = depth.max(1 + value.depth());
        }
        if weight > VALUE_LIMIT {
            return Err(Diagnostic::new(
                "E0312",
                "closure exceeds logical weight limit (4 MiB)",
                span,
            )
            .into());
        }
        if depth > VALUE_DEPTH_LIMIT {
            return Err(Diagnostic::new(
                "E0317",
                "closure capture nesting exceeds value depth limit (64)",
                span,
            )
            .into());
        }
        let mut captures = BTreeMap::new();
        for name in &data.captures {
            self.core.charge(name.text.len(), span)?;
            captures.insert(
                name.text.clone(),
                self.core.copy(
                    locals.get(&name.text).ok_or_else(|| invariant(name.span))?,
                    name.span,
                )?,
            );
        }
        self.closures.insert(data.keyword.start, data);
        self.core.value(
            Value::Closure(Arc::new(ClosureValue {
                definition: data.keyword.start,
                captures,
                weight,
                depth,
            })),
            span,
        )
    }
    pub(super) fn call_closure(
        &mut self,
        value: &ClosureValue,
        arguments: &'p [Expr],
        span: Span,
        locals: &Locals,
    ) -> Result<Value, Signal> {
        self.core.charge(32, span)?;
        let values = arguments
            .iter()
            .map(|a| self.expression(a, locals))
            .collect::<Result<Vec<_>, _>>()?;
        self.call_closure_values(value, values, span)
    }
    pub(super) fn call_closure_values(
        &mut self,
        value: &ClosureValue,
        values: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        let definition = *self
            .closures
            .get(&value.definition)
            .ok_or_else(|| invariant(span))?;
        if definition.params.len() != values.len() {
            return Err(invariant(span).into());
        }
        let mut frame = Locals::new();
        for (name, captured) in &value.captures {
            self.core.charge(name.len(), span)?;
            frame.insert(name.clone(), self.core.copy(captured, span)?);
        }
        for (parameter, value) in definition.params.iter().zip(values) {
            frame.insert(parameter.name.text.clone(), value);
        }
        self.core.function_depth += 1;
        self.core.metrics.closure_calls += 1;
        let returned = self.statements(
            &definition.body.statements,
            &mut frame,
            definition.body.span,
        );
        self.core.function_depth -= 1;
        match returned {
            Ok(Flow::Return(value)) | Err(Signal::Propagate(value)) => Ok(value),
            Ok(Flow::Next) => Ok(Value::Unit),
            Err(Signal::Trap(diagnostic)) => Err(Signal::Trap(diagnostic)),
            _ => Err(invariant(span).into()),
        }
    }
}
