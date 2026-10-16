//! Direct structured-IR evaluator. No source AST reconstruction or fallback.
use super::*;
use crate::ir::{self, CallTarget, Document, FunctionId, Location, NodeId, Operation, SlotId};
mod calls;
mod control;
mod values;
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClosureValue {
    pub(super) definition: FunctionId,
    pub(super) captures: Vec<Value>,
    pub(super) weight: usize,
    pub(super) depth: usize,
}
struct Frame {
    owner: FunctionId,
    slots: Vec<Option<Value>>,
}
impl Frame {
    fn get(&self, id: SlotId, span: Span) -> Result<&Value, Signal> {
        self.slots
            .get(id.index())
            .and_then(Option::as_ref)
            .ok_or_else(|| invariant(span).into())
    }
    fn bind(&mut self, id: SlotId, value: Value, span: Span) -> Result<(), Signal> {
        let slot = self
            .slots
            .get_mut(id.index())
            .ok_or_else(|| invariant(span))?;
        if slot.is_some() {
            return Err(invariant(span).into());
        }
        *slot = Some(value);
        Ok(())
    }
}
struct Vm<'a> {
    document: &'a Document,
    core: Core<'a>,
    bases: Vec<usize>,
    capture_order: Vec<Vec<usize>>,
    limits: ir::VmLimits,
    live: usize,
    peak: usize,
}
impl Vm<'_> {
    fn span(&self, location: Location) -> Span {
        let base = self.bases[location.source.index()];
        Span::new(base + location.span.start, base + location.span.end)
    }
    fn node_span(&self, id: NodeId) -> Span {
        self.span(self.document.nodes[id.index()].location)
    }
    fn error(&self, mut diagnostic: Diagnostic) -> ir::Error {
        for (source, base) in self.bases.iter().enumerate() {
            if diagnostic.span.start >= *base
                && diagnostic.span.end <= base + self.document.sources[source].text.len()
            {
                diagnostic.span.start -= base;
                diagnostic.span.end -= base;
                return ir::Error {
                    path: self.document.sources[source].path.clone(),
                    diagnostic,
                };
            }
        }
        ir::Error {
            path: self.document.sources[self.document.entry.index()]
                .path
                .clone(),
            diagnostic: invariant(Span::new(0, 0)),
        }
    }
    fn frame(&mut self, owner: FunctionId, span: Span) -> Result<Frame, Signal> {
        let count = self.document.functions[owner.index()].slots.len();
        let live = self
            .live
            .checked_add(count)
            .filter(|n| *n <= self.limits.live_slots)
            .ok_or_else(|| {
                Diagnostic::new(
                    "E0320",
                    format!(
                        "IR live frame-slot limit exceeded ({})",
                        self.limits.live_slots
                    ),
                    span,
                )
            })?;
        let mut slots = Vec::new();
        slots
            .try_reserve_exact(count)
            .map_err(|_| Diagnostic::new("E0320", "IR frame allocation failed", span))?;
        slots.resize_with(count, || None);
        self.live = live;
        self.peak = self.peak.max(live);
        Ok(Frame { owner, slots })
    }
    fn body(&mut self, id: NodeId, frame: &mut Frame) -> Result<Flow, Signal> {
        let Operation::Block { statements, locals } = &self.document.nodes[id.index()].operation
        else {
            return Err(invariant(self.node_span(id)).into());
        };
        let outcome = match self.core.enter(self.node_span(id)) {
            Err(error) => Err(error),
            Ok(()) => {
                let result = (|| {
                    for statement in statements {
                        self.core.tick(self.node_span(*statement))?;
                        let flow = self.statement(*statement, frame)?;
                        if !matches!(flow, Flow::Next) {
                            return Ok(flow);
                        }
                    }
                    Ok(Flow::Next)
                })();
                self.core.depth -= 1;
                result
            }
        };
        for slot in locals {
            frame.slots[slot.index()] = None;
        }
        outcome
    }
    fn statement(&mut self, id: NodeId, frame: &mut Frame) -> Result<Flow, Signal> {
        if self.document.nodes[id.index()].owner != frame.owner {
            return Err(invariant(self.node_span(id)).into());
        }
        self.core.enter(self.node_span(id))?;
        let result = self.statement_inner(id, frame);
        self.core.depth -= 1;
        result
    }
    fn statement_inner(&mut self, id: NodeId, frame: &mut Frame) -> Result<Flow, Signal> {
        let node = &self.document.nodes[id.index()];
        let span = self.node_span(id);
        match &node.operation {
            Operation::Bind { slot, value } => {
                let value = self.expression(*value, frame)?;
                frame.bind(*slot, value, span)?;
            }
            Operation::Assign {
                slot,
                path,
                value,
                site,
            } => self.assign(frame, *slot, path, *value, *site)?,
            Operation::Scope { body } => return self.body(*body, frame),
            Operation::If {
                condition,
                then_branch,
                else_branch,
            } => {
                return match self.expression(*condition, frame)? {
                    Value::Bool(true) => self.body(*then_branch, frame),
                    Value::Bool(false) => {
                        if let Some(otherwise) = else_branch {
                            self.core.tick(self.node_span(*otherwise))?;
                            self.statement(*otherwise, frame)
                        } else {
                            Ok(Flow::Next)
                        }
                    }
                    _ => Err(invariant(self.node_span(*condition)).into()),
                };
            }
            Operation::For {
                slot,
                collection,
                body,
                site,
            } => {
                let snapshot = self.expression(*collection, frame)?;
                let elements = super::iteration::elements(snapshot, self.node_span(*collection))?;
                let site = self.span(*site);
                for value in elements {
                    self.core.tick(site)?;
                    let value = self.core.value(value, site)?;
                    frame.bind(*slot, value, site)?;
                    match self.body(*body, frame)? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        other => return Ok(other),
                    }
                }
            }
            Operation::While { condition, body } => loop {
                match self.expression(*condition, frame)? {
                    Value::Bool(false) => break,
                    Value::Bool(true) => {}
                    _ => return Err(invariant(self.node_span(*condition)).into()),
                }
                match self.body(*body, frame)? {
                    Flow::Next | Flow::Continue => {}
                    Flow::Break => break,
                    other => return Ok(other),
                }
            },
            Operation::Match { value, arms } => return self.match_statement(frame, *value, arms),
            Operation::Using { .. } => return self.using_statement(frame, id),
            Operation::Break => return Ok(Flow::Break),
            Operation::Continue => return Ok(Flow::Continue),
            Operation::Return { value } => {
                return Ok(Flow::Return(
                    value.map_or(Ok(Value::Unit), |v| self.expression(v, frame))?,
                ));
            }
            Operation::Discard { value } => {
                self.expression(*value, frame)?;
            }
            _ => return Err(invariant(span).into()),
        }
        Ok(Flow::Next)
    }
    fn expression(&mut self, id: NodeId, frame: &Frame) -> Result<Value, Signal> {
        let span = self.node_span(id);
        if self.document.nodes[id.index()].owner != frame.owner {
            return Err(invariant(span).into());
        }
        self.core.tick(span)?;
        self.core.enter(span)?;
        let result = self.expression_inner(id, frame);
        self.core.depth -= 1;
        result
    }
    fn expression_inner(&mut self, id: NodeId, frame: &Frame) -> Result<Value, Signal> {
        let node = &self.document.nodes[id.index()];
        let span = self.node_span(id);
        match &node.operation {
            Operation::Int { value } => self.core.value(Value::Int(*value), span),
            Operation::Bool { value } => self.core.value(Value::Bool(*value), span),
            Operation::Text { value } => {
                self.core.charge(32 + value.len(), span)?;
                Ok(Value::Text(value.clone()))
            }
            Operation::Load { slot, .. } => self.core.copy(frame.get(*slot, span)?, span),
            Operation::FunctionReference { function, .. } => {
                let name = &self.document.functions[function.index()].runtime_name;
                self.core.charge(name.len(), span)?;
                self.core.value(
                    Value::IrFunction {
                        definition: function.0,
                        weight: 32 + name.len(),
                    },
                    span,
                )
            }
            Operation::Closure { function, captures } => {
                self.closure_value(frame, *function, captures, span)
            }
            Operation::List { elements } => {
                if elements.len() > LIST_LIMIT {
                    return Err(Diagnostic::new(
                        "E0312",
                        "List literal exceeds element limit (65536)",
                        span,
                    )
                    .into());
                }
                let values = elements
                    .iter()
                    .map(|e| self.expression(*e, frame))
                    .collect::<Result<Vec<_>, _>>()?;
                self.core.list(values, span)
            }
            Operation::Index { collection, index } => {
                let base = self.access(*collection, frame)?;
                let at = self.expression(*index, frame)?;
                match self.core.access_index(base, &at, self.node_span(*index))? {
                    Access::Borrowed(v) => self.core.copy(v, span),
                    Access::Owned(v) => Ok(v),
                }
            }
            Operation::Field {
                record,
                field,
                site,
            } => {
                let base = self.access(*record, frame)?;
                match self.core.access_field(
                    base,
                    &self.document.fields[field.index()].name,
                    self.span(*site),
                )? {
                    Access::Borrowed(v) => self.core.copy(v, span),
                    Access::Owned(v) => Ok(v),
                }
            }
            Operation::Construct {
                declaration,
                fields,
                call_syntax,
                ..
            } => self.construct(frame, *declaration, None, fields, *call_syntax, span),
            Operation::Variant {
                variant, fields, ..
            } => {
                let v = &self.document.variants[variant.index()];
                self.construct(frame, v.declaration, Some(&v.name), fields, false, span)
            }
            Operation::Propagate { operand, .. } => self.propagate(frame, *operand, span),
            Operation::Unary { op, operand } => match (op, self.expression(*operand, frame)?) {
                (UnaryOp::Negate, Value::Int(value)) => {
                    value.checked_neg().map(Value::Int).ok_or_else(|| {
                        Diagnostic::new("E0302", "Int arithmetic overflow", span).into()
                    })
                }
                (UnaryOp::Not, Value::Bool(value)) => Ok(Value::Bool(!value)),
                _ => Err(invariant(span).into()),
            },
            Operation::Binary { op, left, right } => self.binary(frame, *op, *left, *right, span),
            Operation::Call {
                target, arguments, ..
            } => self.call(frame, target, arguments, span),
            _ => Err(invariant(span).into()),
        }
    }
    fn access<'f>(&mut self, id: NodeId, frame: &'f Frame) -> Result<Access<'f>, Signal> {
        let span = self.node_span(id);
        match &self.document.nodes[id.index()].operation {
            Operation::Load { slot, .. } => {
                self.core.tick(span)?;
                self.core.enter(span)?;
                self.core.depth -= 1;
                Ok(Access::Borrowed(frame.get(*slot, span)?))
            }
            Operation::Index { collection, index } => {
                self.core.tick(span)?;
                self.core.enter(span)?;
                let result = (|| {
                    let base = self.access(*collection, frame)?;
                    let at = self.expression(*index, frame)?;
                    self.core.access_index(base, &at, self.node_span(*index))
                })();
                self.core.depth -= 1;
                result
            }
            Operation::Field {
                record,
                field,
                site,
            } => {
                self.core.tick(span)?;
                self.core.enter(span)?;
                let result = (|| {
                    let base = self.access(*record, frame)?;
                    self.core.access_field(
                        base,
                        &self.document.fields[field.index()].name,
                        self.span(*site),
                    )
                })();
                self.core.depth -= 1;
                result
            }
            _ => self.expression(id, frame).map(Access::Owned),
        }
    }
}
impl<'host> lists::Machine<'host> for Vm<'host> {
    fn kernel(&mut self) -> &mut Core<'host> {
        &mut self.core
    }
    fn invoke(&mut self, callback: &Value, args: Vec<Value>, span: Span) -> Result<Value, Signal> {
        self.invoke_callable(callback, args, span)
    }
}
pub(super) fn execute<'a>(
    document: &'a Document,
    host: &'a mut crate::host_io::IoHost,
    limits: ir::VmLimits,
) -> ir::VmRun {
    let started = super::platform::Timer::start();
    let checkpoint = host.resource_checkpoint();
    let mut total = 0;
    let bases = document
        .sources
        .iter()
        .map(|s| {
            let base = total;
            total += s.text.len() + 1;
            base
        })
        .collect();
    let capture_order = document
        .functions
        .iter()
        .map(|f| {
            let mut order: Vec<_> = (0..f.captures.len()).collect();
            order.sort_by_key(|i| &f.slots[f.captures[*i].index()].name);
            order
        })
        .collect();
    let mut vm = Vm {
        document,
        core: Core::new(host),
        bases,
        capture_order,
        limits,
        live: 0,
        peak: 0,
    };
    let script = &document.functions[document.script.index()];
    let span = vm.node_span(script.body);
    let outcome = match vm.frame(document.script, span) {
        Ok(mut frame) => vm.body(script.body, &mut frame),
        Err(error) => Err(error),
    };
    vm.core.host.close_resources_after(
        checkpoint,
        if outcome.is_err() {
            crate::host_io::CloseReason::Trap
        } else {
            crate::host_io::CloseReason::ScopeExit
        },
    );
    let result = outcome
        .map_err(|signal| match signal {
            Signal::Trap(d) => d,
            Signal::Propagate(_) => invariant(span),
        })
        .and_then(|flow| match flow {
            Flow::Next => Ok(std::mem::take(&mut vm.core.output)),
            _ => Err(invariant(span)),
        })
        .map_err(|d| vm.error(d));
    vm.core.metrics.steps = STEP_LIMIT - vm.core.steps;
    vm.core.metrics.value_work = WORK_LIMIT - vm.core.work;
    vm.core.metrics.elapsed_ns = started.elapsed_ns();
    ir::VmRun {
        result,
        metrics: vm.core.metrics,
        vm: ir::VmStats {
            live_slot_limit: limits.live_slots,
            peak_slots: vm.peak,
        },
    }
}
