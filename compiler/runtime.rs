use crate::builtins::Intrinsic;
use crate::diagnostic::{Diagnostic, Span};
use crate::syntax::*;
use std::collections::BTreeMap;
use std::sync::Arc;
mod closures;
mod iteration;
mod kernel;
mod lists;
pub(crate) mod native;
mod platform;
#[cfg(test)]
mod representation_tests;
mod vm;
use kernel::Core;
use platform::with_stack;

const STEP_LIMIT: usize = 10_000;
const DEPTH_LIMIT: usize = 96;
const OUTPUT_LIMIT: usize = 1_048_576;
const LIST_LIMIT: usize = 65_536;
const VALUE_LIMIT: usize = 4 * 1_048_576;
const WORK_LIMIT: usize = 64 * 1_048_576;
const VALUE_DEPTH_LIMIT: usize = 64;
fn stack_error(span: Span) -> Diagnostic {
    Diagnostic::new("E0321", "cannot allocate runtime worker stack", span)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Value {
    Int(i64),
    Bool(bool),
    Text(String),
    Function(String),
    Closure(Arc<ClosureValue>),
    IrFunction { definition: u32, weight: usize },
    IrClosure(Arc<vm::ClosureValue>),
    List { elements: Vec<Value>, weight: usize },
    Record(Box<RecordValue>),
    Enum(Box<EnumValue>),
    Authority(crate::host_io::Capability),
    ReadHandle(crate::host_io::ReadHandle),
    WriteHandle(crate::host_io::WriteHandle),
    Unit,
}
// Private backing only: language copies remain eager, independent deep clones.
// Keeping large nominal payloads out of each cell also benefits scalar lists.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordValue {
    type_id: String,
    fields: BTreeMap<String, Value>,
    weight: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct EnumValue {
    type_id: String,
    variant: String,
    fields: BTreeMap<String, Value>,
    weight: usize,
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct ClosureValue {
    definition: usize,
    captures: BTreeMap<String, Value>,
    weight: usize,
    depth: usize,
}
impl Value {
    fn weight(&self) -> usize {
        match self {
            Self::Text(t) | Self::Function(t) => 32 + t.len(),
            Self::Closure(value) => value.weight,
            Self::IrFunction { weight, .. } => *weight,
            Self::IrClosure(value) => value.weight,
            Self::List { weight, .. } => *weight,
            Self::Record(value) => value.weight,
            Self::Enum(value) => value.weight,
            _ => 32,
        }
    }
    fn depth(&self) -> usize {
        match self {
            Self::List { elements, .. } => 1 + elements.iter().map(Self::depth).max().unwrap_or(0),
            Self::Closure(value) => value.depth,
            Self::IrClosure(value) => value.depth,
            Self::Record(value) => 1 + value.fields.values().map(Self::depth).max().unwrap_or(0),
            Self::Enum(value) => 1 + value.fields.values().map(Self::depth).max().unwrap_or(0),
            _ => 0,
        }
    }
}

enum RuntimeProjection<'a> {
    Index(u64, Span),
    Field(&'a str, Span),
}
impl RuntimeProjection<'_> {
    fn get<'a>(&self, value: &'a Value) -> Result<&'a Value, Diagnostic> {
        match self {
            Self::Index(at, span) => list_element(value, *at, *span),
            Self::Field(name, span) => field_element(value, name, *span),
        }
    }
}

/// A development interpreter, with host-protection limits, not a security sandbox.
pub fn execute(program: &Program) -> Result<Vec<String>, Diagnostic> {
    execute_with_io(program, &mut crate::host_io::IoHost::default())
}
pub fn execute_with_io(
    program: &Program,
    host: &mut crate::host_io::IoHost,
) -> Result<Vec<String>, Diagnostic> {
    execute_measured(program, host).result
}
pub(crate) fn execute_measured(
    program: &Program,
    host: &mut crate::host_io::IoHost,
) -> crate::execution::MeasuredRun<Diagnostic> {
    with_stack(|| execute_inner(program, host)).unwrap_or_else(|_| crate::execution::MeasuredRun {
        result: Err(stack_error(program.span)),
        metrics: crate::execution::Metrics::default(),
    })
}
fn execute_inner(
    program: &Program,
    host: &mut crate::host_io::IoHost,
) -> crate::execution::MeasuredRun<Diagnostic> {
    let started = platform::Timer::start();
    let checkpoint = host.resource_checkpoint();
    let mut runtime = Runtime {
        program,
        functions: program
            .functions
            .iter()
            .map(|f| (f.name.text.as_str(), f))
            .collect(),
        closures: BTreeMap::new(),
        core: Core::new(host),
    };
    let execution = runtime.statements(&program.statements, &mut Locals::new(), program.span);
    runtime.core.host.close_resources_after(
        checkpoint,
        if execution.is_err() {
            crate::host_io::CloseReason::Trap
        } else {
            crate::host_io::CloseReason::ScopeExit
        },
    );
    let result = execution
        .map_err(|signal| match signal {
            Signal::Trap(diagnostic) => diagnostic,
            Signal::Propagate(_) => invariant(program.span),
        })
        .and_then(|flow| match flow {
            Flow::Next => Ok(std::mem::take(&mut runtime.core.output)),
            _ => Err(invariant(program.span)),
        });
    runtime.core.metrics.steps = STEP_LIMIT - runtime.core.steps;
    runtime.core.metrics.value_work = WORK_LIMIT - runtime.core.work;
    runtime.core.metrics.elapsed_ns = started.elapsed_ns();
    crate::execution::MeasuredRun {
        result,
        metrics: runtime.core.metrics,
    }
}
pub(crate) fn execute_ir(
    document: &crate::ir::Document,
    host: &mut crate::host_io::IoHost,
    limits: crate::ir::VmLimits,
) -> crate::ir::VmRun {
    with_stack(|| vm::execute(document, host, limits)).unwrap_or_else(|_| {
        let location =
            document.nodes[document.functions[document.script.0 as usize].body.0 as usize].location;
        crate::ir::VmRun {
            result: Err(crate::ir::Error {
                path: document.sources[location.source.0 as usize].path.clone(),
                diagnostic: stack_error(location.span),
            }),
            metrics: crate::execution::Metrics::default(),
            vm: crate::ir::VmStats {
                live_slot_limit: limits.live_slots,
                peak_slots: 0,
            },
        }
    })
}

#[derive(Debug)]
enum Signal {
    Trap(Diagnostic),
    Propagate(Value),
}
impl From<Diagnostic> for Signal {
    fn from(diagnostic: Diagnostic) -> Self {
        Self::Trap(diagnostic)
    }
}

enum Flow {
    Next,
    Return(Value),
    Break,
    Continue,
}
enum Access<'a> {
    Borrowed(&'a Value),
    Owned(Value),
}
impl Access<'_> {
    fn value(&self) -> &Value {
        match self {
            Self::Borrowed(v) => v,
            Self::Owned(v) => v,
        }
    }
}
struct Locals {
    frames: Vec<BTreeMap<String, Value>>,
}
impl Locals {
    fn new() -> Self {
        Self {
            frames: vec![BTreeMap::new()],
        }
    }
    fn get(&self, name: &str) -> Option<&Value> {
        self.frames.iter().rev().find_map(|map| map.get(name))
    }
    fn insert(&mut self, name: String, value: Value) {
        self.frames
            .last_mut()
            .expect("scope frame")
            .insert(name, value);
    }
    fn assign(&mut self, name: &str, value: Value) -> bool {
        if let Some(slot) = self
            .frames
            .iter_mut()
            .rev()
            .find_map(|map| map.get_mut(name))
        {
            *slot = value;
            true
        } else {
            false
        }
    }
    fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.frames.iter_mut().rev().find_map(|m| m.get_mut(name))
    }
}
fn invariant(span: Span) -> Diagnostic {
    Diagnostic::new(
        "E0399",
        "runtime invariant violated: expected checked program",
        span,
    )
}

struct Runtime<'a> {
    program: &'a Program,
    functions: BTreeMap<&'a str, &'a Function>,
    closures: BTreeMap<usize, &'a Closure>,
    core: Core<'a>,
}

impl<'p> Runtime<'p> {
    fn statements(
        &mut self,
        statements: &'p [Stmt],
        locals: &mut Locals,
        span: Span,
    ) -> Result<Flow, Signal> {
        self.core.enter(span)?;
        let result = (|| {
            for statement in statements {
                self.core.tick(statement.span)?;
                let flow = self.statement(statement, locals)?;
                if !matches!(flow, Flow::Next) {
                    return Ok(flow);
                }
            }
            Ok(Flow::Next)
        })();
        self.core.depth -= 1;
        result
    }
    fn block(&mut self, body: &'p Block, locals: &mut Locals) -> Result<Flow, Signal> {
        locals.frames.push(BTreeMap::new());
        let result = self.statements(&body.statements, locals, body.span);
        locals.frames.pop();
        result
    }
    fn statement(&mut self, statement: &'p Stmt, locals: &mut Locals) -> Result<Flow, Signal> {
        self.core.enter(statement.span)?;
        let result = self.statement_inner(statement, locals);
        self.core.depth -= 1;
        result
    }
    fn using_statement(
        &mut self,
        data: &'p Using,
        span: Span,
        locals: &mut Locals,
    ) -> Result<Flow, Signal> {
        let Using {
            name,
            value,
            body,
            error,
            else_body,
        } = data;

        let Value::Enum(payload) = self.expression(value, locals)? else {
            return Err(invariant(value.span).into());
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
            return Err(invariant(value.span).into());
        }
        if variant == "Opened" {
            let handle = fields.remove("file").ok_or_else(|| invariant(value.span))?;
            if !matches!(
                (&handle, type_id.as_str()),
                (Value::ReadHandle(_), "std:fs#ReadOpenResult")
                    | (Value::WriteHandle(_), "std:fs#WriteOpenResult")
            ) {
                return Err(invariant(value.span).into());
            }
            locals.frames.push(BTreeMap::new());
            locals.insert(name.text.clone(), handle.clone());
            let outcome = self.statements(&body.statements, locals, body.span);
            locals.frames.pop();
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
                        || matches!(&outcome,Ok(Flow::Return(Value::Enum(value))) if value.type_id==crate::stdlib::RESULT_RUNTIME_NAME && value.variant=="Err");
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
            return Err(invariant(value.span).into());
        }
        let error_value = fields
            .remove("error")
            .ok_or_else(|| invariant(value.span))?;
        locals.frames.push(BTreeMap::new());
        if error.text != "_" {
            locals.insert(error.text.clone(), error_value);
        }
        let outcome = self.statements(&else_body.statements, locals, else_body.span);
        locals.frames.pop();
        outcome
    }
    fn statement_inner(
        &mut self,
        statement: &'p Stmt,
        locals: &mut Locals,
    ) -> Result<Flow, Signal> {
        match &statement.kind {
            StmtKind::Using { data } => return self.using_statement(data, statement.span, locals),
            StmtKind::Binding { name, value, .. } => {
                let value = self.expression(value, locals)?;
                locals.insert(name.text.clone(), value);
            }
            StmtKind::Assign {
                name,
                path: projections,
                value,
            } => {
                let mut path = Vec::new();
                let mut slot = locals.get(&name.text).ok_or_else(|| invariant(name.span))?;
                for projection in projections {
                    let step = match projection {
                        Projection::Index { index } => {
                            let at = self.expression(index, locals)?;
                            RuntimeProjection::Index(index_number(&at, index.span)?, index.span)
                        }
                        Projection::Field { name } => {
                            RuntimeProjection::Field(&name.text, name.span)
                        }
                    };
                    slot = step.get(slot)?;
                    path.push(step);
                }
                let old_weight = slot.weight();
                let replacement = self.expression(value, locals)?;
                if !path.is_empty() {
                    self.core.charge(replacement.weight(), value.span)?;
                    if path.len() + replacement.depth() > VALUE_DEPTH_LIMIT {
                        return Err((Diagnostic::new(
                            "E0317",
                            "updated value nesting exceeds prototype limit (64)",
                            value.span,
                        ))
                        .into());
                    }
                }
                let delta = replacement.weight() as isize - old_weight as isize;
                let mut ancestor = locals.get(&name.text).expect("checked assignment");
                for step in &path {
                    let weight = match ancestor {
                        Value::List { weight, .. } => weight,
                        Value::Record(value) => &value.weight,
                        _ => return Err((invariant(name.span)).into()),
                    };
                    if weight
                        .checked_add_signed(delta)
                        .is_none_or(|w| w > VALUE_LIMIT)
                    {
                        return Err((Diagnostic::new(
                            "E0312",
                            "updated container exceeds logical weight limit (4 MiB)",
                            value.span,
                        ))
                        .into());
                    }
                    ancestor = step.get(ancestor)?;
                }
                self.core.charge(32 * path.len(), name.span)?;
                if path.is_empty() {
                    if !locals.assign(&name.text, replacement) {
                        return Err((invariant(name.span)).into());
                    }
                } else {
                    let mut target = locals.get_mut(&name.text).expect("checked assignment");
                    for step in path {
                        let weight = match target {
                            Value::List { weight, .. } => weight,
                            Value::Record(value) => &mut value.weight,
                            _ => return Err((invariant(name.span)).into()),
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
                            _ => return Err((invariant(name.span)).into()),
                        };
                    }
                    *target = replacement;
                }
            }
            StmtKind::Block { body } => return self.block(body, locals),
            StmtKind::Match { value, arms } => {
                let Value::Enum(payload) = self.expression(value, locals)? else {
                    return Err((invariant(value.span)).into());
                };
                let EnumValue {
                    type_id,
                    variant,
                    fields,
                    ..
                } = *payload;
                for arm in arms {
                    self.core.tick(arm.span)?;
                    if arm.pattern.enum_name.text == type_id && arm.pattern.variant.text == variant
                    {
                        let mut bindings = BTreeMap::new();
                        for field in &arm.pattern.fields {
                            if field.binding.text != "_" {
                                let payload = fields
                                    .get(&field.name.text)
                                    .ok_or_else(|| invariant(field.name.span))?;
                                bindings.insert(
                                    field.binding.text.clone(),
                                    self.core.copy(payload, field.binding.span)?,
                                );
                            }
                        }
                        locals.frames.push(bindings);
                        let result = self.statements(&arm.body.statements, locals, arm.body.span);
                        locals.frames.pop();
                        return result;
                    }
                }
                return Err((invariant(value.span)).into());
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                return match self.expression(condition, locals)? {
                    Value::Bool(true) => self.block(then_branch, locals),
                    Value::Bool(false) => {
                        if let Some(otherwise) = else_branch {
                            self.core.tick(otherwise.span)?;
                            self.statement(otherwise, locals)
                        } else {
                            Ok(Flow::Next)
                        }
                    }
                    _ => Err((invariant(condition.span)).into()),
                };
            }
            StmtKind::For {
                name,
                collection,
                body,
            } => {
                let snapshot = self.expression(collection, locals)?;
                let elements = iteration::elements(snapshot, collection.span)?;
                for value in elements {
                    self.core.tick(name.span)?;
                    let value = self.core.value(value, name.span)?;
                    locals
                        .frames
                        .push(BTreeMap::from([(name.text.clone(), value)]));
                    let outcome = self.statements(&body.statements, locals, body.span);
                    locals.frames.pop();
                    match outcome? {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break,
                        returned @ Flow::Return(_) => return Ok(returned),
                    }
                }
            }
            StmtKind::While { condition, body } => loop {
                match self.expression(condition, locals)? {
                    Value::Bool(false) => break,
                    Value::Bool(true) => {}
                    _ => return Err((invariant(condition.span)).into()),
                }
                match self.block(body, locals)? {
                    Flow::Next | Flow::Continue => {}
                    Flow::Break => break,
                    returned @ Flow::Return(_) => return Ok(returned),
                }
            },
            StmtKind::Break => return Ok(Flow::Break),
            StmtKind::Continue => return Ok(Flow::Continue),
            StmtKind::Return { value } => {
                return Ok(Flow::Return(if let Some(value) = value {
                    self.expression(value, locals)?
                } else {
                    Value::Unit
                }));
            }
            StmtKind::Expression { value } => {
                self.expression(value, locals)?;
            }
        }
        Ok(Flow::Next)
    }
    fn expression(&mut self, expr: &'p Expr, locals: &Locals) -> Result<Value, Signal> {
        self.core.tick(expr.span)?;
        self.core.enter(expr.span)?;
        let result = self.expression_inner(expr, locals);
        self.core.depth -= 1;
        result
    }
    fn expression_inner(&mut self, expr: &'p Expr, locals: &Locals) -> Result<Value, Signal> {
        let overflow = || {
            Signal::Trap(Diagnostic::new(
                "E0302",
                "Int arithmetic overflow",
                expr.span,
            ))
        };
        let invariant = || {
            Signal::Trap(Diagnostic::new(
                "E0399",
                "runtime invariant violated: expected checked program",
                expr.span,
            ))
        };
        match &expr.kind {
            ExprKind::Closure { data } => self.closure_value(data, expr.span, locals),
            ExprKind::Int { value } => self.core.value(Value::Int(*value), expr.span),
            ExprKind::FunctionReference { callee, .. } => {
                self.core.charge(callee.text.len(), expr.span)?;
                self.core
                    .value(Value::Function(callee.text.clone()), expr.span)
            }
            ExprKind::Bool { value } => self.core.value(Value::Bool(*value), expr.span),
            ExprKind::Text { value } => {
                self.core.charge(32 + value.len(), expr.span)?;
                Ok(Value::Text(value.clone()))
            }
            ExprKind::Name { name } => self
                .core
                .copy(locals.get(&name.text).ok_or_else(invariant)?, expr.span),
            ExprKind::List { elements } => {
                if elements.len() > LIST_LIMIT {
                    return Err((Diagnostic::new(
                        "E0312",
                        "List literal exceeds element limit (65536)",
                        expr.span,
                    ))
                    .into());
                }
                let values = elements
                    .iter()
                    .map(|e| self.expression(e, locals))
                    .collect::<Result<Vec<_>, _>>()?;
                self.core.list(values, expr.span)
            }
            ExprKind::Index { collection, index } => {
                let base = self.access(collection, locals)?;
                let at = self.expression(index, locals)?;
                match self.core.access_index(base, &at, index.span)? {
                    Access::Borrowed(v) => self.core.copy(v, expr.span),
                    Access::Owned(v) => Ok(v),
                }
            }
            ExprKind::Field { record, name } => {
                let base = self.access(record, locals)?;
                match self.core.access_field(base, &name.text, name.span)? {
                    Access::Borrowed(v) => self.core.copy(v, expr.span),
                    Access::Owned(v) => Ok(v),
                }
            }
            ExprKind::Construct { callee, fields, .. } => {
                let mut values = Vec::new();
                for field in fields {
                    values.push((
                        field.name.text.as_str(),
                        self.expression(&field.value, locals)?,
                    ));
                }
                let record = self
                    .program
                    .records
                    .iter()
                    .find(|r| r.name.text == callee.text)
                    .ok_or_else(invariant)?;
                self.core.record(&record.name.text, values, expr.span)
            }
            ExprKind::Variant {
                enum_name,
                variant,
                fields,
                ..
            } => {
                let mut values = Vec::new();
                for field in fields {
                    values.push((
                        field.name.text.as_str(),
                        self.expression(&field.value, locals)?,
                    ));
                }
                self.core
                    .enum_value(&enum_name.text, &variant.text, values, expr.span)
            }
            ExprKind::Propagate { operand, .. } => {
                let value = self.expression(operand, locals)?;
                match value {
                    Value::Enum(mut payload)
                        if payload.type_id == crate::stdlib::RESULT_RUNTIME_NAME
                            && payload.variant == "Ok" =>
                    {
                        payload.fields.remove("value").ok_or_else(invariant)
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
                            Err(invariant())
                        }
                    }
                    _ => Err(invariant()),
                }
            }
            ExprKind::Unary { op, operand } => match (op, self.expression(operand, locals)?) {
                (UnaryOp::Negate, Value::Int(v)) => {
                    v.checked_neg().map(Value::Int).ok_or_else(overflow)
                }
                (UnaryOp::Not, Value::Bool(v)) => Ok(Value::Bool(!v)),
                _ => Err(invariant()),
            },
            ExprKind::Binary { op, left, right } => {
                let a = self.expression(left, locals)?;
                if *op == BinaryOp::And && a == Value::Bool(false) {
                    return Ok(Value::Bool(false));
                }
                if *op == BinaryOp::Or && a == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
                let b = self.expression(right, locals)?;
                match (op, a, b) {
                    (BinaryOp::And, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a && b)),
                    (BinaryOp::Or, Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(a || b)),
                    (BinaryOp::Equal, a, b) => {
                        self.core.charge(a.weight() + b.weight(), expr.span)?;
                        self.core.value(Value::Bool(a == b), expr.span)
                    }
                    (BinaryOp::NotEqual, a, b) => {
                        self.core.charge(a.weight() + b.weight(), expr.span)?;
                        self.core.value(Value::Bool(a != b), expr.span)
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
                            return Err((Diagnostic::new(
                                "E0312",
                                "List concatenation exceeds size limit",
                                expr.span,
                            ))
                            .into());
                        }
                        a.extend(b);
                        self.core.list(a, expr.span)
                    }
                    (BinaryOp::Add, Value::Text(mut a), Value::Text(b)) => {
                        if a.len().saturating_add(b.len()) > OUTPUT_LIMIT {
                            return Err((Diagnostic::new(
                                "E0303",
                                "Text value exceeds prototype limit (1 MiB)",
                                expr.span,
                            ))
                            .into());
                        }
                        a.push_str(&b);
                        self.core.value(Value::Text(a), expr.span)
                    }
                    (op, Value::Int(a), Value::Int(b)) => match op {
                        BinaryOp::Add => a.checked_add(b).map(Value::Int).ok_or_else(overflow),
                        BinaryOp::Subtract => a.checked_sub(b).map(Value::Int).ok_or_else(overflow),
                        BinaryOp::Multiply => a.checked_mul(b).map(Value::Int).ok_or_else(overflow),
                        BinaryOp::Divide if b == 0 => {
                            Err((Diagnostic::new("E0304", "division by zero", right.span)).into())
                        }
                        BinaryOp::Divide => a.checked_div(b).map(Value::Int).ok_or_else(overflow),
                        BinaryOp::Remainder if b == 0 => {
                            Err((Diagnostic::new("E0306", "remainder by zero", right.span)).into())
                        }
                        BinaryOp::Remainder => {
                            a.checked_rem(b).map(Value::Int).ok_or_else(overflow)
                        }
                        BinaryOp::Less => Ok(Value::Bool(a < b)),
                        BinaryOp::LessEqual => Ok(Value::Bool(a <= b)),
                        BinaryOp::Greater => Ok(Value::Bool(a > b)),
                        BinaryOp::GreaterEqual => Ok(Value::Bool(a >= b)),
                        _ => Err(invariant()),
                    },
                    _ => Err(invariant()),
                }
            }
            ExprKind::Call {
                callee, arguments, ..
            } => {
                let target = match locals.get(&callee.text) {
                    Some(Value::Closure(value)) => {
                        return self.call_closure(value, arguments, expr.span, locals);
                    }
                    Some(Value::Function(target)) => target.clone(),
                    Some(_) => return Err(invariant()),
                    None => callee.text.clone(),
                };
                self.core.charge(target.len(), expr.span)?;
                let intrinsic = Intrinsic::from_name(&target);
                if intrinsic == Some(Intrinsic::Len) {
                    let value = self.access(&arguments[0], locals)?;
                    return self.core.length(value.value(), expr.span);
                }
                let values: Vec<Value> = arguments
                    .iter()
                    .map(|a| self.expression(a, locals))
                    .collect::<Result<_, _>>()?;
                if let Some(intrinsic) = intrinsic {
                    self.intrinsic(intrinsic, values, expr.span)
                } else {
                    if let Some(record) =
                        self.program.records.iter().find(|r| r.name.text == target)
                    {
                        return self.core.record(&record.name.text, Vec::new(), expr.span);
                    }
                    self.call_named_values(&target, values, expr.span)
                }
            }
        }
    }
    // Read through named list paths without cloning every ancestor. The final
    // value is still copied when it becomes an owned language value.
    fn access<'a>(&mut self, expr: &'p Expr, locals: &'a Locals) -> Result<Access<'a>, Signal> {
        match &expr.kind {
            ExprKind::Name { name } => {
                self.core.tick(expr.span)?;
                self.core.enter(expr.span)?;
                self.core.depth -= 1;
                Ok(Access::Borrowed(
                    locals.get(&name.text).ok_or_else(|| invariant(expr.span))?,
                ))
            }
            ExprKind::Index { collection, index } => {
                self.core.tick(expr.span)?;
                self.core.enter(expr.span)?;
                let result = (|| {
                    let base = self.access(collection, locals)?;
                    let at = self.expression(index, locals)?;
                    self.core.access_index(base, &at, index.span)
                })();
                self.core.depth -= 1;
                result
            }
            ExprKind::Field { record, name } => {
                self.core.tick(expr.span)?;
                self.core.enter(expr.span)?;
                let result = (|| {
                    let base = self.access(record, locals)?;
                    self.core.access_field(base, &name.text, name.span)
                })();
                self.core.depth -= 1;
                result
            }
            _ => self.expression(expr, locals).map(Access::Owned),
        }
    }
    fn intrinsic(
        &mut self,
        intrinsic: Intrinsic,
        args: Vec<Value>,
        span: Span,
    ) -> Result<Value, Signal> {
        if matches!(
            intrinsic,
            Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold
        ) {
            self.native_list(intrinsic, args, span)
        } else {
            self.core.intrinsic(intrinsic, args, span)
        }
    }
}

// Language Int indices retain their full nonnegative range on every target.
// Host offset conversion must never choose the language bounds diagnostic.
fn index_number(value: &Value, span: Span) -> Result<u64, Diagnostic> {
    let Value::Int(n) = value else {
        return Err(invariant(span));
    };
    u64::try_from(*n)
        .map_err(|_| Diagnostic::new("E0310", "index must be nonnegative and addressable", span))
}
fn field_element<'a>(value: &'a Value, name: &str, span: Span) -> Result<&'a Value, Diagnostic> {
    let Value::Record(value) = value else {
        return Err(invariant(span));
    };
    value.fields.get(name).ok_or_else(|| invariant(span))
}
fn list_element(value: &Value, index: u64, span: Span) -> Result<&Value, Diagnostic> {
    let Value::List { elements, .. } = value else {
        return Err(invariant(span));
    };
    if index >= elements.len() as u64 {
        return Err(Diagnostic::new(
            "E0310",
            "List index is out of bounds",
            span,
        ));
    }
    Ok(&elements[usize::try_from(index).expect("bounded List index")])
}
fn display_size(value: &Value, nested: bool) -> Option<usize> {
    match value {
        Value::Int(n) => Some(n.to_string().len()),
        Value::Bool(b) => Some(if *b { 4 } else { 5 }),
        Value::Unit
        | Value::Authority(_)
        | Value::ReadHandle(_)
        | Value::WriteHandle(_)
        | Value::Function(_)
        | Value::IrFunction { .. }
        | Value::IrClosure(_)
        | Value::Closure(_) => None,
        Value::Text(t) if !nested => Some(t.len()),
        Value::Text(t) => Some(
            2 + t
                .chars()
                .map(|c| match c {
                    '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
                    c if c < '\u{20}' => 6,
                    c => c.len_utf8(),
                })
                .sum::<usize>(),
        ),
        Value::Record(value) => {
            let fields = &value.fields;
            fields
                .iter()
                .try_fold(2 + 2 * fields.len().saturating_sub(1), |n, (name, v)| {
                    n.checked_add(name.len() + 2)?
                        .checked_add(display_size(v, true)?)
                })
        }
        Value::Enum(value) => value.fields.iter().try_fold(
            value.variant.len() + 2 + 2 * value.fields.len().saturating_sub(1),
            |n, (name, v)| {
                n.checked_add(name.len() + 2)?
                    .checked_add(display_size(v, true)?)
            },
        ),
        Value::List { elements, .. } => elements
            .iter()
            .try_fold(2 + 2 * elements.len().saturating_sub(1), |n, v| {
                n.checked_add(display_size(v, true)?)
            }),
    }
}
fn display(value: &Value, nested: bool, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::Int(n) => write!(out, "{n}").expect("String formatting"),
        Value::Bool(b) => write!(out, "{b}").expect("String formatting"),
        Value::Text(t) if nested => {
            out.push_str(&serde_json::to_string(t).expect("Text serialization"))
        }
        Value::Text(t) => out.push_str(t),
        Value::Record(value) => display_fields(&value.fields, out),
        Value::Enum(value) => {
            out.push_str(&value.variant);
            display_fields(&value.fields, out);
        }
        Value::List { elements, .. } => {
            out.push('[');
            for (i, v) in elements.iter().enumerate() {
                if i != 0 {
                    out.push_str(", ");
                }
                display(v, true, out);
            }
            out.push(']');
        }
        Value::Unit
        | Value::Authority(_)
        | Value::ReadHandle(_)
        | Value::WriteHandle(_)
        | Value::Function(_)
        | Value::IrFunction { .. }
        | Value::IrClosure(_)
        | Value::Closure(_) => {
            unreachable!("checked printable value")
        }
    }
}
fn display_fields(fields: &BTreeMap<String, Value>, out: &mut String) {
    out.push('{');
    for (i, (name, value)) in fields.iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        out.push_str(name);
        out.push_str(": ");
        display(value, true, out);
    }
    out.push('}');
}
