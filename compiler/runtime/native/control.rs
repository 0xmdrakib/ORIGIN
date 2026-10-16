use super::*;
impl Machine<'_> {
    pub fn assign(
        &mut self,
        frame: &mut Frame,
        slot: u32,
        projections: &[Projection],
        rhs: Expression,
        name_span: Span,
        value_span: Span,
    ) -> Result<(), Signal> {
        let mut path = Vec::new();
        let mut current = frame.get(slot, name_span)?;
        for projection in projections {
            let step = match projection {
                Projection::Index { expression, span } => {
                    let at = expression(self, frame)?;
                    RuntimeProjection::Index(index_number(&at.0, *span)?, *span)
                }
                Projection::Field { name, span } => RuntimeProjection::Field(name, *span),
            };
            current = step.get(current)?;
            path.push(step);
        }
        let old_weight = current.weight();
        let replacement = rhs(self, frame)?.0;
        if !path.is_empty() {
            self.core.charge(replacement.weight(), value_span)?;
            if path.len() + replacement.depth() > VALUE_DEPTH_LIMIT {
                return Err(Diagnostic::new(
                    "E0317",
                    "updated value nesting exceeds prototype limit (64)",
                    value_span,
                )
                .into());
            }
        }
        let delta = replacement.weight() as isize - old_weight as isize;
        let mut ancestor = frame.get(slot, name_span)?;
        for step in &path {
            let weight = match ancestor {
                Value::List { weight, .. } => weight,
                Value::Record(value) => &value.weight,
                _ => return Err(invariant(name_span).into()),
            };
            if weight
                .checked_add_signed(delta)
                .is_none_or(|w| w > VALUE_LIMIT)
            {
                return Err(Diagnostic::new(
                    "E0312",
                    "updated container exceeds logical weight limit (4 MiB)",
                    value_span,
                )
                .into());
            }
            ancestor = step.get(ancestor)?;
        }
        self.core.charge(32 * path.len(), name_span)?;
        if path.is_empty() {
            frame.slots[slot as usize] = Some(replacement);
        } else {
            let mut target = frame.slots[slot as usize]
                .as_mut()
                .ok_or_else(|| invariant(name_span))?;
            for step in path {
                let weight = match target {
                    Value::List { weight, .. } => weight,
                    Value::Record(value) => &mut value.weight,
                    _ => return Err(invariant(name_span).into()),
                };
                *weight = weight
                    .checked_add_signed(delta)
                    .expect("preflighted container weight");
                target = match (step, target) {
                    (RuntimeProjection::Index(at, _), Value::List { elements, .. }) => {
                        &mut elements[usize::try_from(at).expect("preflighted List index")]
                    }
                    (RuntimeProjection::Field(name, _), Value::Record(value)) => {
                        value.fields.get_mut(name).expect("checked field")
                    }
                    _ => return Err(invariant(name_span).into()),
                };
            }
            *target = replacement;
        }
        Ok(())
    }
    pub fn match_value(
        &mut self,
        frame: &mut Frame,
        value: Val,
        arms: &[Arm],
        span: Span,
    ) -> Outcome {
        let Value::Enum(payload) = value.0 else {
            return Err(invariant(span).into());
        };
        let EnumValue {
            type_id,
            variant,
            fields,
            ..
        } = *payload;
        for arm in arms {
            self.core.tick(arm.span)?;
            if type_id == arm.type_name && variant == arm.variant {
                for binding in arm.bindings {
                    if let Some(slot) = binding.slot {
                        let payload = fields
                            .get(binding.name)
                            .ok_or_else(|| invariant(binding.field_span))?;
                        let copied = self.core.copy(payload, binding.span)?;
                        frame.bind(slot, copied, binding.span)?;
                    }
                }
                return (arm.body)(self, frame);
            }
        }
        Err(invariant(span).into())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn using_value(
        &mut self,
        frame: &mut Frame,
        value: Val,
        slot: u32,
        body: Body,
        error: Option<u32>,
        error_site: Span,
        else_body: Body,
        span: Span,
        value_span: Span,
    ) -> Outcome {
        let Value::Enum(payload) = value.0 else {
            return Err(invariant(value_span).into());
        };
        let EnumValue {
            type_id,
            variant,
            mut fields,
            ..
        } = *payload;
        if !matches!(
            type_id.as_str(),
            "std:fs#ReadOpenResult" | "std:fs#WriteOpenResult"
        ) {
            return Err(invariant(value_span).into());
        }
        if variant == "Opened" {
            let handle = fields.remove("file").ok_or_else(|| invariant(value_span))?;
            if !matches!(
                (&handle, type_id.as_str()),
                (Value::ReadHandle(_), "std:fs#ReadOpenResult")
                    | (Value::WriteHandle(_), "std:fs#WriteOpenResult")
            ) {
                return Err(invariant(value_span).into());
            }
            frame.bind(slot, handle.clone(), span)?;
            let outcome = body(self, frame);
            use crate::host_io::CloseReason;
            let reason = match &outcome {
                Ok(Flow::Next) => CloseReason::ScopeExit,
                Ok(Flow::Return(_)) => CloseReason::Return,
                Ok(Flow::Break) => CloseReason::Break,
                Ok(Flow::Continue) => CloseReason::Continue,
                Err(Signal(Exit::Propagate(_))) => CloseReason::Propagate,
                Err(Signal(Exit::Trap(_))) => CloseReason::Trap,
            };
            match handle {
                Value::ReadHandle(handle) => {
                    if !self.core.host.close_read(&handle, reason) {
                        return Err(invariant(span).into());
                    }
                }
                Value::WriteHandle(handle) => {
                    let failure_exit = outcome.is_err()
                        || matches!(&outcome,Ok(Flow::Return(Val(Value::Enum(value)))) if value.type_id==crate::stdlib::RESULT_RUNTIME_NAME&&value.variant=="Err");
                    let closed = self
                        .core
                        .host
                        .close_write(&handle, reason, !failure_exit)
                        .ok_or_else(|| invariant(span))?;
                    if closed.missing_finish {
                        return Err(Diagnostic::new("E0280","writer left a successful path without attempting finalization",Span::new(span.start,span.start+5)).help("call fs.finish on the using-owned writer; return or propagate a Result error to abort").into());
                    }
                }
                _ => unreachable!(),
            }
            return outcome;
        }
        if variant != "Failed" {
            return Err(invariant(value_span).into());
        }
        let error_value = fields
            .remove("error")
            .ok_or_else(|| invariant(value_span))?;
        if let Some(slot) = error {
            frame.bind(slot, error_value, error_site)?;
        }
        else_body(self, frame)
    }
}
