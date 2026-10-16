//! Provisional compiled-code runtime bridge; no AST/IR operation dispatcher.
use super::{
    Access as ValueAccess, Core, EnumValue, LIST_LIMIT, OUTPUT_LIMIT, RuntimeProjection,
    STEP_LIMIT, Signal as Exit, VALUE_DEPTH_LIMIT, VALUE_LIMIT, Value, WORK_LIMIT, index_number,
    invariant, lists, vm,
};
use crate::{
    diagnostic::{Diagnostic, Span},
    execution::Metrics,
    host_io::IoHost,
    ir,
};
use std::sync::Arc;
pub mod component;
mod control;
#[cfg(feature = "native-host")]
mod driver;
mod values;
pub use crate::{
    builtins::Intrinsic,
    syntax::{BinaryOp, UnaryOp},
};
#[cfg(feature = "native-host")]
pub use driver::driver;
pub const ABI_VERSION: u32 = 2;
#[derive(Debug)]
pub struct Val(Value);
pub struct Elements(super::iteration::Elements);
impl Iterator for Elements {
    type Item = Val;
    fn next(&mut self) -> Option<Val> {
        self.0.next().map(Val)
    }
}
#[derive(Debug)]
pub struct Signal(Exit);
impl From<Exit> for Signal {
    fn from(value: Exit) -> Self {
        Self(value)
    }
}
impl From<Diagnostic> for Signal {
    fn from(value: Diagnostic) -> Self {
        Self(Exit::Trap(value))
    }
}
#[derive(Debug)]
pub enum Flow {
    Next,
    Return(Val),
    Break,
    Continue,
}
pub type Outcome = Result<Flow, Signal>;
pub type ValueResult = Result<Val, Signal>;
pub struct Access<'a>(ValueAccess<'a>);
pub type AccessResult<'a> = Result<Access<'a>, Signal>;
pub type Body = fn(&mut Machine<'_>, &mut Frame) -> Outcome;
pub type Expression = fn(&mut Machine<'_>, &Frame) -> ValueResult;
#[derive(Clone, Copy)]
pub enum Kind {
    Script,
    Named,
    Closure,
}
pub struct Source {
    pub path: &'static str,
    pub text: &'static str,
}
pub struct Slot {
    pub name: &'static str,
}
pub struct Function {
    pub kind: Kind,
    pub name: &'static str,
    pub slots: &'static [Slot],
    pub parameters: &'static [u32],
    pub captures: &'static [u32],
    pub entry_only: bool,
    pub body: Body,
    pub span: Span,
}
pub struct Program {
    pub abi: u32,
    pub entry: u32,
    pub sources: &'static [Source],
    pub functions: &'static [Function],
    pub script: u32,
}
pub struct Capture {
    pub source: u32,
    pub target: u32,
    pub span: Span,
}
pub struct Pattern {
    pub name: &'static str,
    pub slot: Option<u32>,
    pub field_span: Span,
    pub span: Span,
}
pub struct Arm {
    pub type_name: &'static str,
    pub variant: &'static str,
    pub bindings: &'static [Pattern],
    pub span: Span,
    pub body: Body,
}
pub enum Projection {
    Index { expression: Expression, span: Span },
    Field { name: &'static str, span: Span },
}
pub struct Callable(Value);
pub struct Frame {
    owner: u32,
    slots: Vec<Option<Value>>,
}
impl Frame {
    fn get(&self, slot: u32, span: Span) -> Result<&Value, Signal> {
        self.slots
            .get(slot as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| invariant(span).into())
    }
    fn bind(&mut self, slot: u32, value: Value, span: Span) -> Result<(), Signal> {
        let target = self
            .slots
            .get_mut(slot as usize)
            .ok_or_else(|| invariant(span))?;
        if target.is_some() {
            return Err(invariant(span).into());
        }
        *target = Some(value);
        Ok(())
    }
}
pub struct Machine<'a> {
    program: &'static Program,
    core: Core<'a>,
    limits: ir::VmLimits,
    live: usize,
    peak: usize,
    capture_order: Vec<Vec<usize>>,
}
pub struct Run {
    pub result: Result<Vec<String>, ir::Error>,
    pub metrics: Metrics,
    pub frames: ir::VmStats,
}
fn value(result: Result<Value, Exit>) -> ValueResult {
    result.map(Val).map_err(Signal)
}
impl Machine<'_> {
    pub fn elements(&self, value: Val, span: Span) -> Result<Elements, Signal> {
        super::iteration::elements(value.0, span)
            .map(Elements)
            .map_err(Signal)
    }
    pub fn iteration_value(&mut self, value_: Val, span: Span) -> ValueResult {
        self.core.tick(span)?;
        value(self.core.value(value_.0, span))
    }
    pub fn tick(&mut self, span: Span) -> Result<(), Signal> {
        self.core.tick(span).map_err(Signal)
    }
    pub fn expression(
        &mut self,
        owner: u32,
        frame: &Frame,
        span: Span,
        body: impl FnOnce(&mut Self, &Frame) -> ValueResult,
    ) -> ValueResult {
        if owner != frame.owner {
            return Err(invariant(span).into());
        }
        self.core.tick(span)?;
        self.core.enter(span)?;
        let result = body(self, frame);
        self.core.depth -= 1;
        result
    }
    pub fn statement(
        &mut self,
        owner: u32,
        frame: &mut Frame,
        span: Span,
        body: impl FnOnce(&mut Self, &mut Frame) -> Outcome,
    ) -> Outcome {
        if owner != frame.owner {
            return Err(invariant(span).into());
        }
        self.core.enter(span)?;
        let result = body(self, frame);
        self.core.depth -= 1;
        result
    }
    pub fn block(
        &mut self,
        frame: &mut Frame,
        span: Span,
        locals: &[u32],
        body: impl FnOnce(&mut Self, &mut Frame) -> Outcome,
    ) -> Outcome {
        let result = match self.core.enter(span) {
            Err(error) => Err(Signal(error)),
            Ok(()) => {
                let result = body(self, frame);
                self.core.depth -= 1;
                result
            }
        };
        for slot in locals {
            if let Some(target) = frame.slots.get_mut(*slot as usize) {
                *target = None;
            } else {
                return Err(invariant(span).into());
            }
        }
        result
    }
    pub fn int(&mut self, value_: i64, span: Span) -> ValueResult {
        value(self.core.value(Value::Int(value_), span))
    }
    pub fn boolean(&mut self, value_: bool, span: Span) -> ValueResult {
        value(self.core.value(Value::Bool(value_), span))
    }
    pub fn text(&mut self, text: &str, span: Span) -> ValueResult {
        self.core.charge(32 + text.len(), span)?;
        Ok(Val(Value::Text(text.into())))
    }
    pub fn raw_bool(&self, v: bool) -> Val {
        Val(Value::Bool(v))
    }
    pub fn unit(&self) -> Val {
        Val(Value::Unit)
    }
    pub fn condition(&self, v: &Val, span: Span) -> Result<bool, Signal> {
        if let Val(Value::Bool(b)) = v {
            Ok(*b)
        } else {
            Err(invariant(span).into())
        }
    }
    pub fn load(&mut self, frame: &Frame, slot: u32, span: Span) -> ValueResult {
        value(self.core.copy(frame.get(slot, span)?, span))
    }
    pub fn bind(
        &mut self,
        frame: &mut Frame,
        slot: u32,
        value: Val,
        span: Span,
    ) -> Result<(), Signal> {
        frame.bind(slot, value.0, span)
    }
    pub fn list(&mut self, values: Vec<Val>, span: Span) -> ValueResult {
        value(
            self.core
                .list(values.into_iter().map(|v| v.0).collect(), span),
        )
    }
    pub fn list_size(&self, size: usize, span: Span) -> Result<(), Signal> {
        if size > LIST_LIMIT {
            Err(Diagnostic::new("E0312", "List literal exceeds element limit (65536)", span).into())
        } else {
            Ok(())
        }
    }
    pub fn record(&mut self, name: &str, fields: Vec<(&str, Val)>, span: Span) -> ValueResult {
        value(self.core.record(
            name,
            fields.into_iter().map(|(n, v)| (n, v.0)).collect(),
            span,
        ))
    }
    pub fn variant(
        &mut self,
        name: &str,
        variant: &str,
        fields: Vec<(&str, Val)>,
        span: Span,
    ) -> ValueResult {
        value(self.core.enum_value(
            name,
            variant,
            fields.into_iter().map(|(n, v)| (n, v.0)).collect(),
            span,
        ))
    }
    pub fn charge(&mut self, size: usize, span: Span) -> Result<(), Signal> {
        self.core.charge(size, span).map_err(Signal)
    }
    pub fn access_load<'f>(
        &mut self,
        owner: u32,
        frame: &'f Frame,
        slot: u32,
        span: Span,
    ) -> AccessResult<'f> {
        if owner != frame.owner {
            return Err(invariant(span).into());
        }
        self.core.tick(span)?;
        self.core.enter(span)?;
        self.core.depth -= 1;
        Ok(Access(ValueAccess::Borrowed(frame.get(slot, span)?)))
    }
    pub fn access_scope<'f>(
        &mut self,
        owner: u32,
        frame: &'f Frame,
        span: Span,
        body: impl FnOnce(&mut Self, &'f Frame) -> AccessResult<'f>,
    ) -> AccessResult<'f> {
        if owner != frame.owner {
            return Err(invariant(span).into());
        }
        self.core.tick(span)?;
        self.core.enter(span)?;
        let result = body(self, frame);
        self.core.depth -= 1;
        result
    }
    pub fn owned_access(&self, v: Val) -> Access<'static> {
        Access(ValueAccess::Owned(v.0))
    }
    pub fn access_field<'f>(
        &mut self,
        base: Access<'f>,
        name: &str,
        span: Span,
    ) -> AccessResult<'f> {
        self.core
            .access_field(base.0, name, span)
            .map(Access)
            .map_err(Signal)
    }
    pub fn access_index<'f>(
        &mut self,
        base: Access<'f>,
        index: Val,
        span: Span,
    ) -> AccessResult<'f> {
        self.core
            .access_index(base.0, &index.0, span)
            .map(Access)
            .map_err(Signal)
    }
    pub fn field(&mut self, base: Access<'_>, name: &str, site: Span, span: Span) -> ValueResult {
        let selected = self.core.access_field(base.0, name, site)?;
        match selected {
            ValueAccess::Borrowed(v) => value(self.core.copy(v, span)),
            ValueAccess::Owned(v) => Ok(Val(v)),
        }
    }
    pub fn index(&mut self, base: Access<'_>, index: Val, site: Span, span: Span) -> ValueResult {
        let selected = self.core.access_index(base.0, &index.0, site)?;
        match selected {
            ValueAccess::Borrowed(v) => value(self.core.copy(v, span)),
            ValueAccess::Owned(v) => Ok(Val(v)),
        }
    }
    pub fn length(&mut self, base: Access<'_>, span: Span) -> ValueResult {
        value(self.core.length(base.0.value(), span))
    }
    pub fn unary(&mut self, op: UnaryOp, v: Val, span: Span) -> ValueResult {
        match (op, v.0) {
            (UnaryOp::Negate, Value::Int(v)) => v
                .checked_neg()
                .map(|n| Val(Value::Int(n)))
                .ok_or_else(|| Diagnostic::new("E0302", "Int arithmetic overflow", span).into()),
            (UnaryOp::Not, Value::Bool(v)) => Ok(Val(Value::Bool(!v))),
            _ => Err(invariant(span).into()),
        }
    }
    pub fn propagate(&mut self, v: Val, span: Span) -> ValueResult {
        match v.0 {
            Value::Enum(mut payload)
                if payload.type_id == crate::stdlib::RESULT_RUNTIME_NAME
                    && payload.variant == "Ok" =>
            {
                payload
                    .fields
                    .remove("value")
                    .map(Val)
                    .ok_or_else(|| invariant(span).into())
            }
            v @ Value::Enum(_) => {
                if matches!(&v,Value::Enum(payload) if payload.type_id==crate::stdlib::RESULT_RUNTIME_NAME&&payload.variant=="Err"&&payload.fields.len()==1&&payload.fields.contains_key("error"))
                {
                    Err(Signal(Exit::Propagate(v)))
                } else {
                    Err(invariant(span).into())
                }
            }
            _ => Err(invariant(span).into()),
        }
    }
}

impl Machine<'_> {
    fn frame(&mut self, owner: u32, span: Span) -> Result<Frame, Signal> {
        let count = self
            .program
            .functions
            .get(owner as usize)
            .ok_or_else(|| invariant(span))?
            .slots
            .len();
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
    pub fn function(&mut self, id: u32, span: Span) -> ValueResult {
        let name = self
            .program
            .functions
            .get(id as usize)
            .ok_or_else(|| invariant(span))?
            .name;
        self.core.charge(name.len(), span)?;
        value(self.core.value(
            Value::IrFunction {
                definition: id,
                weight: 32 + name.len(),
            },
            span,
        ))
    }
    pub fn closure(
        &mut self,
        frame: &Frame,
        id: u32,
        captures: &[Capture],
        span: Span,
    ) -> ValueResult {
        let function = self
            .program
            .functions
            .get(id as usize)
            .ok_or_else(|| invariant(span))?;
        let mut weight = 32usize;
        let mut depth = 1;
        for capture in captures {
            let v = frame.get(capture.source, capture.span)?;
            weight = weight
                .checked_add(function.slots[capture.target as usize].name.len() + v.weight())
                .ok_or_else(|| invariant(span))?;
            depth = depth.max(1 + v.depth());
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
        for c in captures {
            self.core
                .charge(function.slots[c.target as usize].name.len(), span)?;
            values.push(self.core.copy(frame.get(c.source, c.span)?, c.span)?);
        }
        value(self.core.value(
            Value::IrClosure(Arc::new(vm::ClosureValue {
                definition: ir::FunctionId(id),
                captures: values,
                weight,
                depth,
            })),
            span,
        ))
    }
    pub fn charge_named(&mut self, id: u32, span: Span) -> Result<(), Signal> {
        let f = self
            .program
            .functions
            .get(id as usize)
            .ok_or_else(|| invariant(span))?;
        self.charge(f.name.len(), span)
    }
    pub fn prepare_slot(
        &mut self,
        frame: &Frame,
        slot: u32,
        span: Span,
    ) -> Result<Callable, Signal> {
        let v = frame.get(slot, span)?;
        match v {
            Value::IrFunction { definition, .. } => {
                let size = self.program.functions[*definition as usize].name.len();
                self.core.charge(size, span)?;
            }
            Value::IrClosure(_) => self.core.charge(32, span)?,
            _ => return Err(invariant(span).into()),
        }
        Ok(Callable(v.clone()))
    }
    pub fn call_named(&mut self, id: u32, args: Vec<Val>, span: Span) -> ValueResult {
        self.named_values(id, args.into_iter().map(|v| v.0).collect(), span)
    }
    pub fn call_value(&mut self, callee: Callable, args: Vec<Val>, span: Span) -> ValueResult {
        self.callable_values(&callee.0, args.into_iter().map(|v| v.0).collect(), span)
    }
    fn callable_values(&mut self, callee: &Value, args: Vec<Value>, span: Span) -> ValueResult {
        match callee {
            Value::IrFunction { definition, .. } => self.named_values(*definition, args, span),
            Value::IrClosure(v) => self.closure_values(v, args, span),
            _ => Err(invariant(span).into()),
        }
    }
    fn named_values(&mut self, id: u32, args: Vec<Value>, span: Span) -> ValueResult {
        let f = self
            .program
            .functions
            .get(id as usize)
            .ok_or_else(|| invariant(span))?;
        if !matches!(f.kind, Kind::Named)
            || args.len() != f.parameters.len()
            || (f.entry_only && self.core.function_depth != 0)
        {
            return Err(invariant(span).into());
        }
        let mut frame = self.frame(id, span)?;
        let result = (|| {
            for (slot, v) in f.parameters.iter().zip(args) {
                frame.bind(*slot, v, span)?;
            }
            let previous = self.core.bootstrap;
            self.core.bootstrap |= f.entry_only;
            self.core.function_depth += 1;
            self.core.metrics.named_calls += 1;
            let result = (f.body)(self, &mut frame);
            self.core.function_depth -= 1;
            self.core.bootstrap = previous;
            call_result(result, span)
        })();
        self.live -= frame.slots.len();
        result
    }
    fn closure_values(
        &mut self,
        v: &vm::ClosureValue,
        args: Vec<Value>,
        span: Span,
    ) -> ValueResult {
        let id = v.definition.0;
        let f = self
            .program
            .functions
            .get(id as usize)
            .ok_or_else(|| invariant(span))?;
        if !matches!(f.kind, Kind::Closure)
            || args.len() != f.parameters.len()
            || v.captures.len() != f.captures.len()
        {
            return Err(invariant(span).into());
        }
        let mut frame = self.frame(id, span)?;
        let result = (|| {
            for i in &self.capture_order[id as usize] {
                let slot = f.captures[*i];
                self.core.charge(f.slots[slot as usize].name.len(), span)?;
                frame.bind(slot, self.core.copy(&v.captures[*i], span)?, span)?;
            }
            for (slot, v) in f.parameters.iter().zip(args) {
                frame.bind(*slot, v, span)?;
            }
            self.core.function_depth += 1;
            self.core.metrics.closure_calls += 1;
            let result = (f.body)(self, &mut frame);
            self.core.function_depth -= 1;
            call_result(result, span)
        })();
        self.live -= frame.slots.len();
        result
    }
    pub fn intrinsic(&mut self, intrinsic: Intrinsic, args: Vec<Val>, span: Span) -> ValueResult {
        let args = args.into_iter().map(|v| v.0).collect();
        if matches!(
            intrinsic,
            Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold
        ) {
            value(lists::native_list(self, intrinsic, args, span))
        } else {
            let result = self.core.intrinsic(intrinsic, args, span);
            #[cfg(all(
                feature = "wasm-test-hooks",
                target_arch = "wasm32",
                target_os = "unknown"
            ))]
            if result.is_ok()
                && matches!(intrinsic, Intrinsic::Print)
                && self
                    .core
                    .output
                    .last()
                    .is_some_and(|line| line == "__origin_wasm_checkpoint__")
            {
                // Test-only observation point after Print admission. A host
                // trap/termination here has no forged final report/cleanup.
                #[link(wasm_import_module = "origin_test")]
                unsafe extern "C" {
                    fn checkpoint();
                }
                // SAFETY: fixed scalar-free import, present only in the
                // explicitly receipted instrumented guest dependency graph.
                unsafe { checkpoint() };
            }
            value(result)
        }
    }
    fn error(&self, mut diagnostic: Diagnostic) -> ir::Error {
        let mut base = 0;
        for source in self.program.sources {
            if diagnostic.span.start >= base && diagnostic.span.end <= base + source.text.len() {
                diagnostic.span.start -= base;
                diagnostic.span.end -= base;
                return ir::Error {
                    path: source.path.into(),
                    diagnostic,
                };
            }
            base += source.text.len() + 1;
        }
        ir::Error {
            path: "<native>".into(),
            diagnostic: invariant(Span::new(0, 0)),
        }
    }
}
fn call_result(result: Outcome, span: Span) -> ValueResult {
    match result {
        Ok(Flow::Return(v)) => Ok(v),
        Err(Signal(Exit::Propagate(v))) => Ok(Val(v)),
        Ok(Flow::Next) => Ok(Val(Value::Unit)),
        Err(e) => Err(e),
        _ => Err(invariant(span).into()),
    }
}
impl<'host> lists::Machine<'host> for Machine<'host> {
    fn kernel(&mut self) -> &mut Core<'host> {
        &mut self.core
    }
    fn invoke(&mut self, callee: &Value, args: Vec<Value>, span: Span) -> Result<Value, Exit> {
        let charged = match callee {
            Value::IrFunction { definition, .. } => self.core.charge(
                self.program.functions[*definition as usize].name.len(),
                span,
            ),
            Value::IrClosure(_) => self.core.charge(32, span),
            _ => Err(invariant(span).into()),
        };
        charged?;
        self.callable_values(callee, args, span)
            .map(|v| v.0)
            .map_err(|s| s.0)
    }
}
pub fn run(program: &'static Program, host: &mut IoHost, limits: ir::VmLimits) -> Run {
    super::with_stack(|| run_inner(program, host, limits)).unwrap_or_else(|_| {
        let base: usize = program
            .sources
            .iter()
            .take(program.entry as usize)
            .map(|s| s.text.len() + 1)
            .sum();
        let span = program.functions[program.script as usize].span;
        Run {
            result: Err(ir::Error {
                path: program.sources[program.entry as usize].path.into(),
                diagnostic: super::stack_error(Span::new(
                    span.start.saturating_sub(base),
                    span.end.saturating_sub(base),
                )),
            }),
            metrics: Metrics::default(),
            frames: ir::VmStats {
                live_slot_limit: limits.live_slots,
                peak_slots: 0,
            },
        }
    })
}
fn run_inner(program: &'static Program, host: &mut IoHost, limits: ir::VmLimits) -> Run {
    let started = super::platform::Timer::start();
    let checkpoint = host.resource_checkpoint();
    let mut machine = machine(program, host, limits);
    let f = &program.functions[program.script as usize];
    let outcome = if program.abi != ABI_VERSION {
        Err(invariant(f.span).into())
    } else {
        match machine.frame(program.script, f.span) {
            Err(e) => Err(e),
            Ok(mut frame) => (f.body)(&mut machine, &mut frame),
        }
    };
    machine.core.host.close_resources_after(
        checkpoint,
        if outcome.is_err() {
            crate::host_io::CloseReason::Trap
        } else {
            crate::host_io::CloseReason::ScopeExit
        },
    );
    let result = outcome
        .map_err(|Signal(e)| match e {
            Exit::Trap(d) => d,
            Exit::Propagate(_) => invariant(f.span),
        })
        .and_then(|flow| {
            if matches!(flow, Flow::Next) {
                Ok(std::mem::take(&mut machine.core.output))
            } else {
                Err(invariant(f.span))
            }
        })
        .map_err(|e| machine.error(e));
    machine.core.metrics.steps = STEP_LIMIT - machine.core.steps;
    machine.core.metrics.value_work = WORK_LIMIT - machine.core.work;
    machine.core.metrics.elapsed_ns = started.elapsed_ns();
    Run {
        result,
        metrics: machine.core.metrics,
        frames: ir::VmStats {
            live_slot_limit: limits.live_slots,
            peak_slots: machine.peak,
        },
    }
}
// Script and component calls share exactly the same capture ordering and Core
// construction. A component entry never executes the program's script.
fn machine<'a>(
    program: &'static Program,
    host: &'a mut IoHost,
    limits: ir::VmLimits,
) -> Machine<'a> {
    let capture_order = program
        .functions
        .iter()
        .map(|f| {
            let mut order: Vec<_> = (0..f.captures.len()).collect();
            order.sort_by_key(|i| f.slots[f.captures[*i] as usize].name);
            order
        })
        .collect();
    Machine {
        program,
        core: Core::new(host),
        limits,
        live: 0,
        peak: 0,
        capture_order,
    }
}
