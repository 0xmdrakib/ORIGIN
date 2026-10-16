use super::*;
impl Vm<'_> {
    pub(super) fn assign(
        &mut self,
        frame: &mut Frame,
        slot: SlotId,
        projections: &[ir::Projection],
        value: NodeId,
        site: Location,
    ) -> Result<(), Signal> {
        let name_span = self.span(site);
        let value_span = self.node_span(value);
        let mut path = Vec::new();
        let mut current = frame.get(slot, name_span)?;
        for projection in projections {
            let step = match projection {
                ir::Projection::Index { index } => {
                    let at = self.expression(*index, frame)?;
                    RuntimeProjection::Index(
                        index_number(&at, self.node_span(*index))?,
                        self.node_span(*index),
                    )
                }
                ir::Projection::Field { field, site } => RuntimeProjection::Field(
                    &self.document.fields[field.index()].name,
                    self.span(*site),
                ),
            };
            current = step.get(current)?;
            path.push(step);
        }
        let old_weight = current.weight();
        let replacement = self.expression(value, frame)?;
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
            frame.slots[slot.index()] = Some(replacement);
        } else {
            let mut target = frame.slots[slot.index()]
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
    pub(super) fn match_statement(
        &mut self,
        frame: &mut Frame,
        value: NodeId,
        arms: &[ir::Arm],
    ) -> Result<Flow, Signal> {
        let Value::Enum(payload) = self.expression(value, frame)? else {
            return Err(invariant(self.node_span(value)).into());
        };
        let EnumValue {
            type_id,
            variant,
            fields,
            ..
        } = *payload;
        for arm in arms {
            self.core.tick(self.span(arm.location))?;
            let definition = &self.document.variants[arm.variant.index()];
            if type_id == self.document.declarations[definition.declaration.index()].runtime_name
                && variant == definition.name
            {
                for binding in &arm.bindings {
                    if let Some(slot) = binding.slot {
                        let payload = fields
                            .get(&self.document.fields[binding.field.index()].name)
                            .ok_or_else(|| invariant(self.span(binding.field_site)))?;
                        let copied = self.core.copy(payload, self.span(binding.site))?;
                        frame.bind(slot, copied, self.span(binding.site))?;
                    }
                }
                return self.body(arm.body, frame);
            }
        }
        Err(invariant(self.node_span(value)).into())
    }
    pub(super) fn using_statement(
        &mut self,
        frame: &mut Frame,
        id: NodeId,
    ) -> Result<Flow, Signal> {
        let span = self.node_span(id);
        let Operation::Using {
            slot,
            value,
            body,
            error,
            error_site,
            else_body,
            ..
        } = &self.document.nodes[id.index()].operation
        else {
            return Err(invariant(span).into());
        };
        let Value::Enum(payload) = self.expression(*value, frame)? else {
            return Err(invariant(self.node_span(*value)).into());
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
            return Err(invariant(self.node_span(*value)).into());
        }
        if variant == "Opened" {
            let handle = fields
                .remove("file")
                .ok_or_else(|| invariant(self.node_span(*value)))?;
            if !matches!(
                (&handle, type_id.as_str()),
                (Value::ReadHandle(_), "std:fs#ReadOpenResult")
                    | (Value::WriteHandle(_), "std:fs#WriteOpenResult")
            ) {
                return Err(invariant(self.node_span(*value)).into());
            }
            frame.bind(*slot, handle.clone(), span)?;
            let outcome = self.body(*body, frame);
            use crate::host_io::CloseReason;
            let reason = match &outcome {
                Ok(Flow::Next) => CloseReason::ScopeExit,
                Ok(Flow::Return(_)) => CloseReason::Return,
                Ok(Flow::Break) => CloseReason::Break,
                Ok(Flow::Continue) => CloseReason::Continue,
                Err(Signal::Propagate(_)) => CloseReason::Propagate,
                Err(Signal::Trap(_)) => CloseReason::Trap,
            };
            match handle {
                Value::ReadHandle(handle) => {
                    if !self.core.host.close_read(&handle, reason) {
                        return Err(invariant(span).into());
                    }
                }
                Value::WriteHandle(handle) => {
                    let failure_exit = outcome.is_err()
                        || matches!(&outcome,Ok(Flow::Return(Value::Enum(value))) if value.type_id==crate::stdlib::RESULT_RUNTIME_NAME&&value.variant=="Err");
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
            return Err(invariant(self.node_span(*value)).into());
        }
        let error_value = fields
            .remove("error")
            .ok_or_else(|| invariant(self.node_span(*value)))?;
        if let Some(slot) = error {
            frame.bind(*slot, error_value, self.span(*error_site))?;
        }
        self.body(*else_body, frame)
    }
}
