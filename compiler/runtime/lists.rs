//! Ordered native loops. Owned temporary inputs permit moves without aliases.
use super::*;

impl Runtime<'_> {
    pub(super) fn invoke_callable(
        &mut self,
        callback: &Value,
        arguments: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        match callback {
            Value::Function(name) => {
                self.core.charge(name.len(), span)?;
                self.call_named_values(name, arguments, span)
            }
            Value::Closure(value) => {
                self.core.charge(32, span)?;
                self.call_closure_values(value, arguments, span)
            }
            _ => Err(invariant(span).into()),
        }
    }
    pub(super) fn call_named_values(
        &mut self,
        target: &str,
        values: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        let function = *self.functions.get(target).ok_or_else(|| invariant(span))?;
        if function.params.len() != values.len()
            || (crate::stdlib::bootstrap_name(&function.name.text) && self.core.function_depth != 0)
        {
            return Err(invariant(span).into());
        }
        let mut frame = Locals::new();
        for (param, value) in function.params.iter().zip(values) {
            frame.insert(param.name.text.clone(), value);
        }
        let previous = self.core.bootstrap;
        self.core.bootstrap |= crate::stdlib::bootstrap_name(&function.name.text);
        self.core.function_depth += 1;
        self.core.metrics.named_calls += 1;
        let returned = self.statements(&function.body.statements, &mut frame, function.body.span);
        self.core.function_depth -= 1;
        self.core.bootstrap = previous;
        match returned {
            Ok(Flow::Return(value)) | Err(Signal::Propagate(value)) => Ok(value),
            Ok(Flow::Next) => Ok(Value::Unit),
            Err(Signal::Trap(diagnostic)) => Err(Signal::Trap(diagnostic)),
            _ => Err(invariant(span).into()),
        }
    }
    pub(super) fn native_list(
        &mut self,
        intrinsic: Intrinsic,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        native_list(self, intrinsic, args, span)
    }
}
pub(super) trait Machine<'host> {
    fn kernel(&mut self) -> &mut Core<'host>;
    fn invoke(
        &mut self,
        callback: &Value,
        arguments: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal>;
}
impl<'host> Machine<'host> for Runtime<'host> {
    fn kernel(&mut self) -> &mut Core<'host> {
        &mut self.core
    }
    fn invoke(&mut self, callback: &Value, args: Vec<Value>, span: Span) -> Result<Value, Signal> {
        self.invoke_callable(callback, args, span)
    }
}
pub(super) fn native_list<'host, M: Machine<'host>>(
    machine: &mut M,
    intrinsic: Intrinsic,
    args: Vec<Value>,
    span: Span,
) -> Result<Value, Signal> {
    let mut args = args.into_iter();
    let Some(Value::List { elements, .. }) = args.next() else {
        return Err(invariant(span).into());
    };
    if intrinsic == Intrinsic::ListFold {
        let mut state = args.next().ok_or_else(|| invariant(span))?;
        let callback = args.next().ok_or_else(|| invariant(span))?;
        for value in elements {
            machine.kernel().tick(span)?;
            machine
                .kernel()
                .charge(value.weight() + state.weight(), span)?;
            machine.kernel().metrics.native_callbacks += 1;
            state = machine.invoke(&callback, vec![state, value], span)?;
        }
        return Ok(state);
    }
    let callback = args.next().ok_or_else(|| invariant(span))?;
    let mut output = if intrinsic == Intrinsic::ListMap {
        Vec::with_capacity(elements.len())
    } else {
        Vec::new()
    };
    let mut weight = 32usize;
    for value in elements {
        machine.kernel().tick(span)?;
        let (argument, retained) = if intrinsic == Intrinsic::ListFilter {
            (machine.kernel().copy(&value, span)?, Some(value))
        } else {
            machine.kernel().charge(value.weight(), span)?;
            (value, None)
        };
        machine.kernel().metrics.native_callbacks += 1;
        let result = machine.invoke(&callback, vec![argument], span)?;
        let next = match (intrinsic, result) {
            (Intrinsic::ListMap, result) => Some(result),
            (Intrinsic::ListFilter, Value::Bool(true)) => retained,
            (Intrinsic::ListFilter, Value::Bool(false)) => None,
            _ => return Err(invariant(span).into()),
        };
        if let Some(next) = next {
            weight = weight
                .checked_add(next.weight())
                .ok_or_else(|| invariant(span))?;
            if weight > VALUE_LIMIT || output.len() >= LIST_LIMIT {
                return Err(Diagnostic::new(
                    "E0312",
                    "native list result exceeds logical size limit",
                    span,
                )
                .into());
            }
            if next.depth() >= VALUE_DEPTH_LIMIT {
                return Err(Diagnostic::new(
                    "E0317",
                    "native list result exceeds value depth limit",
                    span,
                )
                .into());
            }
            machine.kernel().charge(next.weight(), span)?;
            output.push(next);
        }
    }
    machine.kernel().charge(32, span)?;
    let result = Value::List {
        elements: output,
        weight,
    };
    machine.kernel().validate_value(&result, span)?;
    Ok(result)
}
