use super::*;
impl Machine<'_> {
    /// Operands have already been evaluated by generated native code. Boolean
    /// short circuiting stays in that code, before evaluating the right operand.
    pub fn binary(&mut self, op: BinaryOp, a: Val, b: Val, span: Span, right: Span) -> ValueResult {
        let overflow = || Signal::from(Diagnostic::new("E0302", "Int arithmetic overflow", span));
        match (op, a.0, b.0) {
            (BinaryOp::And, Value::Bool(a), Value::Bool(b)) => Ok(Val(Value::Bool(a && b))),
            (BinaryOp::Or, Value::Bool(a), Value::Bool(b)) => Ok(Val(Value::Bool(a || b))),
            (BinaryOp::Equal, a, b) => {
                self.core.charge(a.weight() + b.weight(), span)?;
                value(self.core.value(Value::Bool(a == b), span))
            }
            (BinaryOp::NotEqual, a, b) => {
                self.core.charge(a.weight() + b.weight(), span)?;
                value(self.core.value(Value::Bool(a != b), span))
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
                value(self.core.list(a, span))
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
                value(self.core.value(Value::Text(a), span))
            }
            (op, Value::Int(a), Value::Int(b)) => match op {
                BinaryOp::Add => a
                    .checked_add(b)
                    .map(|v| Val(Value::Int(v)))
                    .ok_or_else(overflow),
                BinaryOp::Subtract => a
                    .checked_sub(b)
                    .map(|v| Val(Value::Int(v)))
                    .ok_or_else(overflow),
                BinaryOp::Multiply => a
                    .checked_mul(b)
                    .map(|v| Val(Value::Int(v)))
                    .ok_or_else(overflow),
                BinaryOp::Divide if b == 0 => {
                    Err(Diagnostic::new("E0304", "division by zero", right).into())
                }
                BinaryOp::Divide => a
                    .checked_div(b)
                    .map(|v| Val(Value::Int(v)))
                    .ok_or_else(overflow),
                BinaryOp::Remainder if b == 0 => {
                    Err(Diagnostic::new("E0306", "remainder by zero", right).into())
                }
                BinaryOp::Remainder => a
                    .checked_rem(b)
                    .map(|v| Val(Value::Int(v)))
                    .ok_or_else(overflow),
                BinaryOp::Less => Ok(Val(Value::Bool(a < b))),
                BinaryOp::LessEqual => Ok(Val(Value::Bool(a <= b))),
                BinaryOp::Greater => Ok(Val(Value::Bool(a > b))),
                BinaryOp::GreaterEqual => Ok(Val(Value::Bool(a >= b))),
                _ => Err(invariant(span).into()),
            },
            _ => Err(invariant(span).into()),
        }
    }
}
