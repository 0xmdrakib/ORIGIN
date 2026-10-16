use super::*;
impl Vm<'_> {
    pub(super) fn call(
        &mut self,
        frame: &Frame,
        target: &CallTarget,
        arguments: &[NodeId],
        span: Span,
    ) -> Result<Value, Signal> {
        match target {
            CallTarget::Function { function, .. } => {
                self.core.charge(
                    self.document.functions[function.index()].runtime_name.len(),
                    span,
                )?;
                let values = arguments
                    .iter()
                    .map(|a| self.expression(*a, frame))
                    .collect::<Result<Vec<_>, _>>()?;
                self.named_values(*function, values, span)
            }
            CallTarget::Slot { slot } => {
                let callback = frame.get(*slot, span)?;
                self.charge_callable(callback, span)?;
                let values = arguments
                    .iter()
                    .map(|a| self.expression(*a, frame))
                    .collect::<Result<Vec<_>, _>>()?;
                self.callable_values(callback, values, span)
            }
            CallTarget::Intrinsic { intrinsic } => {
                self.core.charge(intrinsic.name().len(), span)?;
                if *intrinsic == Intrinsic::Len {
                    let base = self.access(arguments[0], frame)?;
                    return self.core.length(base.value(), span);
                }
                let values = arguments
                    .iter()
                    .map(|a| self.expression(*a, frame))
                    .collect::<Result<Vec<_>, _>>()?;
                if matches!(
                    intrinsic,
                    Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold
                ) {
                    lists::native_list(self, *intrinsic, values, span)
                } else {
                    self.core.intrinsic(*intrinsic, values, span)
                }
            }
        }
    }
    fn charge_callable(&mut self, value: &Value, span: Span) -> Result<(), Signal> {
        match value {
            Value::IrFunction { definition, .. } => self.core.charge(
                self.document.functions[*definition as usize]
                    .runtime_name
                    .len(),
                span,
            ),
            Value::IrClosure(_) => self.core.charge(32, span),
            _ => Err(invariant(span).into()),
        }
    }
    pub(super) fn invoke_callable(
        &mut self,
        value: &Value,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        self.charge_callable(value, span)?;
        self.callable_values(value, args, span)
    }
    fn callable_values(
        &mut self,
        value: &Value,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        match value {
            Value::IrFunction { definition, .. } => {
                self.named_values(FunctionId(*definition), args, span)
            }
            Value::IrClosure(value) => self.closure_values(value, args, span),
            _ => Err(invariant(span).into()),
        }
    }
    fn named_values(
        &mut self,
        id: FunctionId,
        values: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        let function = &self.document.functions[id.index()];
        if function.kind != ir::FunctionKind::Named
            || function.parameters.len() != values.len()
            || (function.entry_only && self.core.function_depth != 0)
        {
            return Err(invariant(span).into());
        }
        let mut frame = self.frame(id, span)?;
        let result = (|| {
            for (slot, value) in function.parameters.iter().zip(values) {
                frame.bind(*slot, value, span)?;
            }
            let previous = self.core.bootstrap;
            self.core.bootstrap |= function.entry_only;
            self.core.function_depth += 1;
            self.core.metrics.named_calls += 1;
            let outcome = self.body(function.body, &mut frame);
            self.core.function_depth -= 1;
            self.core.bootstrap = previous;
            call_result(outcome, span)
        })();
        self.live -= frame.slots.len();
        result
    }
    fn closure_values(
        &mut self,
        value: &ClosureValue,
        values: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        let function = &self.document.functions[value.definition.index()];
        if function.kind != ir::FunctionKind::Closure
            || function.parameters.len() != values.len()
            || function.captures.len() != value.captures.len()
        {
            return Err(invariant(span).into());
        }
        let mut frame = self.frame(value.definition, span)?;
        let result = (|| {
            // Match the reference's sorted capture-frame preparation order.
            for position in &self.capture_order[value.definition.index()] {
                let slot = function.captures[*position];
                let name = &function.slots[slot.index()].name;
                self.core.charge(name.len(), span)?;
                let copied = self.core.copy(&value.captures[*position], span)?;
                frame.bind(slot, copied, span)?;
            }
            for (slot, value) in function.parameters.iter().zip(values) {
                frame.bind(*slot, value, span)?;
            }
            self.core.function_depth += 1;
            self.core.metrics.closure_calls += 1;
            let outcome = self.body(function.body, &mut frame);
            self.core.function_depth -= 1;
            call_result(outcome, span)
        })();
        self.live -= frame.slots.len();
        result
    }
    pub(super) fn closure_value(
        &mut self,
        frame: &Frame,
        id: FunctionId,
        captures: &[ir::Capture],
        span: Span,
    ) -> Result<Value, Signal> {
        let function = &self.document.functions[id.index()];
        let mut weight = 32usize;
        let mut depth = 1;
        for capture in captures {
            let value = frame.get(capture.source, self.span(capture.site))?;
            weight = weight
                .checked_add(function.slots[capture.target.index()].name.len() + value.weight())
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
        let mut values = Vec::with_capacity(captures.len());
        for capture in captures {
            self.core
                .charge(function.slots[capture.target.index()].name.len(), span)?;
            let copied = self.core.copy(
                frame.get(capture.source, self.span(capture.site))?,
                self.span(capture.site),
            )?;
            values.push(copied);
        }
        self.core.value(
            Value::IrClosure(Arc::new(ClosureValue {
                definition: id,
                captures: values,
                weight,
                depth,
            })),
            span,
        )
    }
}
fn call_result(outcome: Result<Flow, Signal>, span: Span) -> Result<Value, Signal> {
    match outcome {
        Ok(Flow::Return(value)) | Err(Signal::Propagate(value)) => Ok(value),
        Ok(Flow::Next) => Ok(Value::Unit),
        Err(Signal::Trap(d)) => Err(Signal::Trap(d)),
        _ => Err(invariant(span).into()),
    }
}
