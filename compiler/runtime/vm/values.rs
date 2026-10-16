use super::*;
impl Vm<'_> {
    pub(super) fn construct(
        &mut self,
        frame: &Frame,
        declaration: ir::DeclarationId,
        variant: Option<&str>,
        fields: &[ir::Initializer],
        call_syntax: bool,
        span: Span,
    ) -> Result<Value, Signal> {
        let name = &self.document.declarations[declaration.index()].runtime_name;
        if call_syntax {
            self.core.charge(name.len(), span)?;
        }
        let mut values = Vec::with_capacity(fields.len());
        for field in fields {
            values.push((
                self.document.fields[field.field.index()].name.as_str(),
                self.expression(field.value, frame)?,
            ));
        }
        if let Some(variant) = variant {
            self.core.enum_value(name, variant, values, span)
        } else {
            self.core.record(name, values, span)
        }
    }
    pub(super) fn propagate(
        &mut self,
        frame: &Frame,
        operand: NodeId,
        span: Span,
    ) -> Result<Value, Signal> {
        let value = self.expression(operand, frame)?;
        match value {
            Value::Enum(mut payload)
                if payload.type_id == crate::stdlib::RESULT_RUNTIME_NAME
                    && payload.variant == "Ok" =>
            {
                payload
                    .fields
                    .remove("value")
                    .ok_or_else(|| invariant(span).into())
            }
            value @ Value::Enum(_) => {
                if let Value::Enum(payload) = &value
                    && payload.type_id == crate::stdlib::RESULT_RUNTIME_NAME
                    && payload.variant == "Err"
                    && payload.fields.len() == 1
                    && payload.fields.contains_key("error")
                {
                    Err(Signal::Propagate(value))
                } else {
                    Err(invariant(span).into())
                }
            }
            _ => Err(invariant(span).into()),
        }
    }
    pub(super) fn binary(
        &mut self,
        frame: &Frame,
        op: BinaryOp,
        left: NodeId,
        right: NodeId,
        span: Span,
    ) -> Result<Value, Signal> {
        let a = self.expression(left, frame)?;
        if op == BinaryOp::And && a == Value::Bool(false) {
            return Ok(Value::Bool(false));
        }
        if op == BinaryOp::Or && a == Value::Bool(true) {
            return Ok(Value::Bool(true));
        }
        let b = self.expression(right, frame)?;
        let overflow = || Signal::Trap(Diagnostic::new("E0302", "Int arithmetic overflow", span));
        match (op, a, b) {
            (BinaryOp::And, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a && b)),
            (BinaryOp::Or, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a || b)),
            (BinaryOp::Equal, a, b) => {
                self.core.charge(a.weight() + b.weight(), span)?;
                self.core.value(Value::Bool(a == b), span)
            }
            (BinaryOp::NotEqual, a, b) => {
                self.core.charge(a.weight() + b.weight(), span)?;
                self.core.value(Value::Bool(a != b), span)
            }
            (
                BinaryOp::Add,
                Value::List {
                    elements: mut a,
                    weight: aw,
                },
                Value::List {
                    elements: b,
                    weight: bw,
                },
            ) => {
                if a.len() + b.len() > LIST_LIMIT || aw + bw - 32 > VALUE_LIMIT {
                    return Err(Diagnostic::new(
                        "E0312",
                        "List concatenation exceeds size limit",
                        span,
                    )
                    .into());
                }
                a.extend(b);
                self.core.list(a, span)
            }
            (BinaryOp::Add, Value::Text(mut a), Value::Text(b)) => {
                if a.len().saturating_add(b.len()) > OUTPUT_LIMIT {
                    return Err(Diagnostic::new(
                        "E0303",
                        "Text value exceeds prototype limit (1 MiB)",
                        span,
                    )
                    .into());
                }
                a.push_str(&b);
                self.core.value(Value::Text(a), span)
            }
            (op, Value::Int(a), Value::Int(b)) => match op {
                BinaryOp::Add => a.checked_add(b).map(Value::Int).ok_or_else(overflow),
                BinaryOp::Subtract => a.checked_sub(b).map(Value::Int).ok_or_else(overflow),
                BinaryOp::Multiply => a.checked_mul(b).map(Value::Int).ok_or_else(overflow),
                BinaryOp::Divide if b == 0 => {
                    Err(Diagnostic::new("E0304", "division by zero", self.node_span(right)).into())
                }
                BinaryOp::Divide => a.checked_div(b).map(Value::Int).ok_or_else(overflow),
                BinaryOp::Remainder if b == 0 => {
                    Err(Diagnostic::new("E0306", "remainder by zero", self.node_span(right)).into())
                }
                BinaryOp::Remainder => a.checked_rem(b).map(Value::Int).ok_or_else(overflow),
                BinaryOp::Less => Ok(Value::Bool(a < b)),
                BinaryOp::LessEqual => Ok(Value::Bool(a <= b)),
                BinaryOp::Greater => Ok(Value::Bool(a > b)),
                BinaryOp::GreaterEqual => Ok(Value::Bool(a >= b)),
                _ => Err(invariant(span).into()),
            },
            _ => Err(invariant(span).into()),
        }
    }
}
