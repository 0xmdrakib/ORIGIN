//! Provisional typed entry boundary for compiler-created component bundles.
//! Host bytes select only a fixed role. They never create functions or types.
use super::*;
use crate::component::{Bundle, DataType, Export, Field, Role};
use serde::{Deserializer, Serialize, Serializer, de, ser::SerializeMap};
use std::{collections::BTreeMap, fmt};

mod transport;
#[cfg(feature = "native-host")]
pub use transport::driver;
pub use transport::{Mailbox, invoke};

pub const INVOKE_SCHEMA: &str = "origin.component-invoke/0.1";
pub const RESULT_SCHEMA: &str = "origin.component-result/0.1";
pub const HOST_ABI: &str = "origin.component-host/1";
pub const NODE_LIMIT: usize = 262_144;
// A language enum has three wire nodes (object, variant string, fields object).
// Envelope overhead must not reject an otherwise admissible value-node limit.
const WIRE_NODES: usize = NODE_LIMIT * 3 + 16;
// Enum's {variant,fields} adds a JSON container without adding a language node.
const WIRE_DEPTH: usize = 196;

#[derive(Debug)]
struct AdmissionError(String);
impl fmt::Display for AdmissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
fn admission(message: impl fmt::Display) -> AdmissionError {
    AdmissionError(message.to_string().chars().take(512).collect())
}
#[derive(Debug)]
enum Data {
    Null,
    Bool(bool),
    Text(String),
    List(Vec<Data>),
    Map(BTreeMap<String, Data>),
}

// Bound depth/nodes while decoding, before allocation of an arbitrary JSON tree.
// The serde recursion guard is disabled only for this independently bounded seed.
struct Seed<'a> {
    nodes: &'a mut usize,
    depth: usize,
}
impl<'de> de::DeserializeSeed<'de> for Seed<'_> {
    type Value = Data;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<Data, D::Error> {
        if self.depth > WIRE_DEPTH || *self.nodes >= WIRE_NODES {
            return Err(de::Error::custom(
                "component wire depth/node capacity exceeded",
            ));
        }
        *self.nodes += 1;
        d.deserialize_any(self)
    }
}
impl<'de> de::Visitor<'de> for Seed<'_> {
    type Value = Data;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded lossless component data (JSON numbers are forbidden)")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Data, E> {
        Ok(Data::Null)
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> Result<Data, E> {
        Ok(Data::Bool(v))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> Result<Data, E> {
        if v.len() > OUTPUT_LIMIT {
            return Err(E::custom("component Text exceeds 1 MiB"));
        }
        Ok(Data::Text(v.to_owned()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> Result<Data, E> {
        if v.len() > OUTPUT_LIMIT {
            return Err(E::custom("component Text exceeds 1 MiB"));
        }
        Ok(Data::Text(v))
    }
    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Data, A::Error> {
        let mut values = Vec::new();
        while let Some(v) = seq.next_element_seed(Seed {
            nodes: self.nodes,
            depth: self.depth + 1,
        })? {
            if values.len() >= LIST_LIMIT {
                return Err(de::Error::custom("component array capacity exceeded"));
            }
            values
                .try_reserve(1)
                .map_err(|_| de::Error::custom("cannot reserve component data"))?;
            values.push(v);
        }
        Ok(Data::List(values))
    }
    fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Data, A::Error> {
        let mut values = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            if key.len() > 256 || values.contains_key(&key) {
                return Err(de::Error::custom("duplicate or oversized component field"));
            }
            let v = map.next_value_seed(Seed {
                nodes: self.nodes,
                depth: self.depth + 1,
            })?;
            values.insert(key, v);
        }
        Ok(Data::Map(values))
    }
}
struct Request {
    role: Role,
    arguments: Vec<Data>,
    nodes: usize,
}
fn request(
    bundle: &'static Bundle,
    bytes: &[u8],
) -> Result<(Request, &'static Export), AdmissionError> {
    use de::DeserializeSeed;
    if bytes.len() > crate::virtual_io::REQUEST_BYTES {
        return Err(admission("component request exceeds 18 MiB"));
    }
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    decoder.disable_recursion_limit();
    let mut wire_nodes = 0;
    let data = Seed {
        nodes: &mut wire_nodes,
        depth: 0,
    }
    .deserialize(&mut decoder)
    .map_err(admission)?;
    decoder.end().map_err(admission)?;
    let Data::Map(mut fields) = data else {
        return Err(admission("component invoke must be an object"));
    };
    if fields.len() != 3 {
        return Err(admission(
            "component invoke requires exactly schema_version, role, arguments",
        ));
    }
    if !matches!(fields.remove("schema_version"),Some(Data::Text(v)) if v==INVOKE_SCHEMA) {
        return Err(admission("unsupported component invoke schema"));
    }
    let role = match fields.remove("role") {
        Some(Data::Text(v)) => match v.as_str() {
            "init" => Role::Init,
            "update" => Role::Update,
            "view" => Role::View,
            _ => return Err(admission("unknown component role")),
        },
        _ => return Err(admission("component role must be a string")),
    };
    let Some(Data::List(arguments)) = fields.remove("arguments") else {
        return Err(admission("component arguments must be an array"));
    };
    let export = bundle
        .exports
        .iter()
        .find(|e| e.role == role)
        .ok_or_else(|| admission("component role unavailable"))?;
    if arguments.len() != export.parameters.len() {
        return Err(admission("component argument arity mismatch"));
    }
    let mut nodes = 0;
    for (arg, id) in arguments.iter().zip(export.parameters) {
        validate(bundle.types, *id, arg, 0, &mut nodes)?;
    }
    Ok((
        Request {
            role,
            arguments,
            nodes,
        },
        export,
    ))
}
fn descriptor(types: &'static [DataType], id: u32) -> Result<&'static DataType, AdmissionError> {
    types
        .get(id as usize)
        .ok_or_else(|| admission("invalid compiled component descriptor"))
}
fn decimal(v: &str) -> Option<i64> {
    v.parse::<i64>().ok().filter(|n| n.to_string() == v)
}
fn count(depth: usize, nodes: &mut usize) -> Result<(), AdmissionError> {
    if depth > VALUE_DEPTH_LIMIT || *nodes >= NODE_LIMIT {
        return Err(admission("component value depth/node capacity exceeded"));
    }
    *nodes += 1;
    Ok(())
}
fn fields_weight(
    types: &'static [DataType],
    fields: &'static [Field],
    data: &BTreeMap<String, Data>,
    depth: usize,
    nodes: &mut usize,
) -> Result<usize, AdmissionError> {
    if fields.len() != data.len() {
        return Err(admission("component nominal fields mismatch"));
    }
    let mut weight = 0usize;
    for field in fields {
        let v = data
            .get(field.name)
            .ok_or_else(|| admission("missing component nominal field"))?;
        weight = weight
            .saturating_add(field.name.len())
            .saturating_add(validate(types, field.type_id, v, depth + 1, nodes)?);
    }
    Ok(weight)
}
fn validate(
    types: &'static [DataType],
    id: u32,
    data: &Data,
    depth: usize,
    nodes: &mut usize,
) -> Result<usize, AdmissionError> {
    count(depth, nodes)?;
    if depth >= VALUE_DEPTH_LIMIT
        && matches!(
            descriptor(types, id)?,
            DataType::List(_) | DataType::Record { .. } | DataType::Enum { .. }
        )
    {
        return Err(admission("component value nesting exceeds 64"));
    }
    let weight = match (descriptor(types, id)?, data) {
        (DataType::Int, Data::Text(v)) if decimal(v).is_some() => 32,
        (DataType::Bool, Data::Bool(_)) | (DataType::Unit, Data::Null) => 32,
        (DataType::Text, Data::Text(v)) => 32 + v.len(),
        (DataType::List(child), Data::List(values)) => {
            let mut weight = 32usize;
            for v in values {
                weight = weight.saturating_add(validate(types, *child, v, depth + 1, nodes)?);
            }
            weight
        }
        (
            DataType::Record {
                runtime_name,
                fields,
            },
            Data::Map(values),
        ) => 32 + runtime_name.len() + fields_weight(types, fields, values, depth, nodes)?,
        (
            DataType::Enum {
                runtime_name,
                variants,
            },
            Data::Map(values),
        ) => {
            if values.len() != 2 {
                return Err(admission(
                    "component enum requires exactly variant and fields",
                ));
            }
            let (Some(Data::Text(name)), Some(Data::Map(fields))) =
                (values.get("variant"), values.get("fields"))
            else {
                return Err(admission("component enum shape mismatch"));
            };
            let variant = variants
                .iter()
                .find(|v| v.name == name)
                .ok_or_else(|| admission("unknown component enum variant"))?;
            32 + runtime_name.len()
                + name.len()
                + fields_weight(types, variant.fields, fields, depth, nodes)?
        }
        _ => return Err(admission("component data does not match compiled type")),
    };
    if weight > VALUE_LIMIT {
        return Err(admission("component value exceeds 4 MiB logical weight"));
    }
    Ok(weight)
}
fn materialize_fields(
    machine: &mut Machine<'_>,
    types: &'static [DataType],
    fields: &'static [Field],
    mut values: BTreeMap<String, Data>,
    span: Span,
    nodes: &mut usize,
) -> Result<Vec<(&'static str, Val)>, Signal> {
    // The import construction order is canonical field-name order, independent
    // of JSON key order and source declaration order.
    let mut order: Vec<_> = fields.iter().collect();
    order.sort_by_key(|f| f.name);
    let mut result = Vec::new();
    for field in order {
        let data = values.remove(field.name).ok_or_else(|| invariant(span))?;
        result.push((
            field.name,
            materialize(machine, types, field.type_id, data, span, nodes)?,
        ));
    }
    Ok(result)
}
fn materialize(
    machine: &mut Machine<'_>,
    types: &'static [DataType],
    id: u32,
    data: Data,
    span: Span,
    nodes: &mut usize,
) -> ValueResult {
    let result = match (types.get(id as usize), data) {
        (Some(DataType::Int), Data::Text(v)) => {
            machine.int(decimal(&v).ok_or_else(|| invariant(span))?, span)
        }
        (Some(DataType::Bool), Data::Bool(v)) => machine.boolean(v, span),
        (Some(DataType::Text), Data::Text(v)) => value(machine.core.value(Value::Text(v), span)),
        (Some(DataType::Unit), Data::Null) => Ok(machine.unit()),
        (Some(DataType::List(child)), Data::List(values)) => {
            let mut result = Vec::new();
            for v in values {
                result.push(materialize(machine, types, *child, v, span, nodes)?);
            }
            machine.list(result, span)
        }
        (
            Some(DataType::Record {
                runtime_name,
                fields,
            }),
            Data::Map(values),
        ) => {
            let values = materialize_fields(machine, types, fields, values, span, nodes)?;
            machine.record(runtime_name, values, span)
        }
        (
            Some(DataType::Enum {
                runtime_name,
                variants,
            }),
            Data::Map(mut values),
        ) => {
            let Some(Data::Text(name)) = values.remove("variant") else {
                return Err(invariant(span).into());
            };
            let Some(Data::Map(fields)) = values.remove("fields") else {
                return Err(invariant(span).into());
            };
            let variant = variants
                .iter()
                .find(|v| v.name == name)
                .ok_or_else(|| invariant(span))?;
            let fields = materialize_fields(machine, types, variant.fields, fields, span, nodes)?;
            machine.variant(runtime_name, variant.name, fields, span)
        }
        _ => Err(invariant(span).into()),
    };
    if result.is_ok() {
        *nodes += 1;
    }
    result
}

fn validate_value(
    types: &'static [DataType],
    id: u32,
    value: &Value,
    depth: usize,
    nodes: &mut usize,
) -> Result<(), AdmissionError> {
    count(depth, nodes)?;
    if depth >= VALUE_DEPTH_LIMIT
        && matches!(
            value,
            Value::List { .. } | Value::Record(_) | Value::Enum(_)
        )
    {
        return Err(admission(
            "compiled result nesting capacity invariant failed",
        ));
    }
    match (descriptor(types, id)?, value) {
        (DataType::Int, Value::Int(_))
        | (DataType::Bool, Value::Bool(_))
        | (DataType::Text, Value::Text(_))
        | (DataType::Unit, Value::Unit) => {}
        (DataType::List(child), Value::List { elements, .. }) => {
            for v in elements {
                validate_value(types, *child, v, depth + 1, nodes)?;
            }
        }
        (
            DataType::Record {
                runtime_name,
                fields,
            },
            Value::Record(v),
        ) if *runtime_name == v.type_id => {
            validate_value_fields(types, fields, &v.fields, depth, nodes)?
        }
        (
            DataType::Enum {
                runtime_name,
                variants,
            },
            Value::Enum(v),
        ) if *runtime_name == v.type_id => {
            let variant = variants
                .iter()
                .find(|variant| variant.name == v.variant)
                .ok_or_else(|| admission("compiled result variant mismatch"))?;
            validate_value_fields(types, variant.fields, &v.fields, depth, nodes)?;
        }
        _ => return Err(admission("compiled result type invariant failed")),
    }
    if value.weight() > VALUE_LIMIT
        || matches!(value,Value::Text(v) if v.len()>OUTPUT_LIMIT)
        || matches!(value,Value::List{elements,..} if elements.len()>LIST_LIMIT)
    {
        return Err(admission("compiled result value capacity invariant failed"));
    }
    Ok(())
}

fn validate_value_fields(
    types: &'static [DataType],
    fields: &'static [Field],
    values: &BTreeMap<String, Value>,
    depth: usize,
    nodes: &mut usize,
) -> Result<(), AdmissionError> {
    if fields.len() != values.len() {
        return Err(admission("compiled result fields mismatch"));
    }
    for field in fields {
        validate_value(
            types,
            field.type_id,
            values
                .get(field.name)
                .ok_or_else(|| admission("compiled result missing field"))?,
            depth + 1,
            nodes,
        )?;
    }
    Ok(())
}

// Borrow the accepted return directly. Serialization performs no language copy,
// grants no authority, and cannot convert runtime handles/functions to data.
struct Returned<'a>(&'a Value);
impl Serialize for Returned<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Int(v) => s.serialize_str(&v.to_string()),
            Value::Bool(v) => s.serialize_bool(*v),
            Value::Text(v) => s.serialize_str(v),
            Value::Unit => s.serialize_unit(),
            Value::List { elements, .. } => {
                use serde::ser::SerializeSeq;
                let mut seq = s.serialize_seq(Some(elements.len()))?;
                for v in elements {
                    seq.serialize_element(&Returned(v))?;
                }
                seq.end()
            }
            Value::Record(v) => serialize_fields(&v.fields, s),
            Value::Enum(v) => {
                let mut map = s.serialize_map(Some(2))?;
                map.serialize_entry("variant", &v.variant)?;
                map.serialize_entry("fields", &ReturnedFields(&v.fields))?;
                map.end()
            }
            _ => Err(serde::ser::Error::custom("non-data compiled result")),
        }
    }
}
struct ReturnedFields<'a>(&'a BTreeMap<String, Value>);
impl Serialize for ReturnedFields<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        serialize_fields(self.0, s)
    }
}
fn serialize_fields<S: Serializer>(
    fields: &BTreeMap<String, Value>,
    s: S,
) -> Result<S::Ok, S::Error> {
    let mut map = s.serialize_map(Some(fields.len()))?;
    for (name, value) in fields {
        map.serialize_entry(name, &Returned(value))?;
    }
    map.end()
}

#[derive(Default, Serialize)]
struct Bridge {
    admitted_nodes: usize,
    materialized_nodes: usize,
    encoded_nodes: usize,
    invocations: usize,
    input_value_work: usize,
}
#[derive(Serialize)]
struct ProtocolError<'a> {
    kind: &'a str,
    message: &'a str,
}
#[derive(Serialize)]
struct SourceDiagnostic<'a> {
    severity: &'static str,
    code: &'a str,
    message: &'a str,
    span: Span,
    line: usize,
    column: usize,
    help: &'a Option<String>,
}
#[derive(Serialize)]
struct Envelope<'a> {
    schema_version: &'static str,
    host_abi: &'static str,
    runtime_abi: &'static str,
    integer_encoding: &'static str,
    role: Option<&'static str>,
    status: &'static str,
    stage: &'static str,
    value: Option<Returned<'a>>,
    user_error: Option<Returned<'a>>,
    path: Option<&'a str>,
    diagnostics: Vec<SourceDiagnostic<'a>>,
    error: Option<ProtocolError<'a>>,
    source_schema_version: Option<&'static str>,
    metrics: Option<&'a Metrics>,
    frames: Option<&'a ir::VmStats>,
    io: Option<&'a crate::host_io::IoReport>,
    bridge: &'a Bridge,
}
fn role_name(role: Role) -> &'static str {
    match role {
        Role::Init => "init",
        Role::Update => "update",
        Role::View => "view",
    }
}
impl<'a> Envelope<'a> {
    fn empty(bridge: &'a Bridge) -> Self {
        Self {
            schema_version: RESULT_SCHEMA,
            host_abi: HOST_ABI,
            runtime_abi: crate::wasm::RUNTIME_ABI,
            integer_encoding: "canonical_decimal_strings",
            role: None,
            status: "invalid_request",
            stage: "admission",
            value: None,
            user_error: None,
            path: None,
            diagnostics: Vec::new(),
            error: None,
            source_schema_version: None,
            metrics: None,
            frames: None,
            io: None,
            bridge,
        }
    }
}
fn execute(bundle: &'static Bundle, request: Request, export: &'static Export) -> (u32, Vec<u8>) {
    let mut host = IoHost::with_memory(
        None,
        None,
        crate::host_io::IoLimits::default(),
        crate::host_io::IoPolicy::ExplicitAuthority,
    )
    .expect("default deny-all IO bounds");
    let timer = super::super::platform::Timer::start();
    let checkpoint = host.resource_checkpoint();
    let limits = ir::VmLimits::default();
    let mut machine = super::machine(bundle.program, &mut host, limits);
    let mut bridge = Bridge {
        admitted_nodes: request.nodes,
        ..Bridge::default()
    };
    let mut stage = "input_materialization";
    let outcome = (|| {
        let mut args = Vec::new();
        for (arg, id) in request.arguments.into_iter().zip(export.parameters) {
            args.push(materialize(
                &mut machine,
                bundle.types,
                *id,
                arg,
                export.span,
                &mut bridge.materialized_nodes,
            )?);
        }
        bridge.input_value_work = WORK_LIMIT - machine.core.work;
        stage = "invocation";
        let f = bundle
            .program
            .functions
            .get(export.function as usize)
            .ok_or_else(|| invariant(export.span))?;
        if bundle.program.abi != ABI_VERSION || f.entry_only {
            return Err(invariant(export.span).into());
        }
        machine.charge(f.name.len(), export.span)?;
        machine.call_named(export.function, args, export.span)
    })();
    if stage == "input_materialization" {
        bridge.input_value_work = WORK_LIMIT - machine.core.work;
    }
    bridge.invocations = usize::from(machine.core.metrics.named_calls > 0);
    machine.core.host.close_resources_after(
        checkpoint,
        if outcome.is_err() {
            crate::host_io::CloseReason::Trap
        } else {
            crate::host_io::CloseReason::ScopeExit
        },
    );
    machine.core.metrics.steps = STEP_LIMIT - machine.core.steps;
    machine.core.metrics.value_work = WORK_LIMIT - machine.core.work;
    machine.core.metrics.elapsed_ns = timer.elapsed_ns();
    let metrics = machine.core.metrics.clone();
    let frames = ir::VmStats {
        live_slot_limit: limits.live_slots,
        peak_slots: machine.peak,
    };
    let valid_return = if let Ok(Val(value)) = &outcome {
        let mut nodes = 0;
        let valid = validate_value(bundle.types, export.result, value, 0, &mut nodes).is_ok();
        if valid {
            bridge.encoded_nodes = nodes.saturating_sub(1);
        }
        valid
    } else {
        false
    };
    let io = machine.core.host.report();
    let mut envelope = Envelope::empty(&bridge);
    envelope.role = Some(role_name(request.role));
    envelope.stage = stage;
    envelope.metrics = Some(&metrics);
    envelope.frames = Some(&frames);
    envelope.io = Some(io);
    match outcome {
        Err(Signal(error)) => {
            let diagnostic = match error {
                Exit::Trap(v) => v,
                Exit::Propagate(_) => invariant(export.span),
            };
            if diagnostic.code == "E0399" {
                envelope.status = "backend_error";
                envelope.error = Some(ProtocolError {
                    kind: "backend_invariant",
                    message: "compiled component entry invariant failed",
                });
                return transport::encode(&envelope, 3);
            }
            let error = machine.error(diagnostic);
            let source = bundle
                .program
                .sources
                .iter()
                .find(|s| s.path == error.path)
                .map_or("", |s| s.text);
            let d = &error.diagnostic;
            let (line, column) = crate::diagnostic::position(source, d.span.start);
            envelope.status = "program_error";
            envelope.path = Some(&error.path);
            envelope.source_schema_version = Some(crate::protocol::DIAGNOSTICS_SCHEMA);
            envelope.diagnostics.push(SourceDiagnostic {
                severity: "error",
                code: &d.code,
                message: &d.message,
                span: d.span,
                line,
                column,
                help: &d.help,
            });
            transport::encode(&envelope, 1)
        }
        Ok(Val(value)) => {
            let inner = match &value {
                Value::Enum(v) if valid_return => match v.variant.as_str() {
                    "Ok" => v.fields.get("value").map(|v| ("ok", v)),
                    "Err" => v.fields.get("error").map(|v| ("component_error", v)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((status, inner)) = inner {
                envelope.status = status;
                envelope.stage = "result_encoding";
                if status == "ok" {
                    envelope.value = Some(Returned(inner));
                } else {
                    envelope.user_error = Some(Returned(inner));
                }
                transport::encode(&envelope, u32::from(status != "ok"))
            } else {
                envelope.status = "backend_error";
                envelope.stage = "result_encoding";
                envelope.error = Some(ProtocolError {
                    kind: "backend_invariant",
                    message: "compiled component return violates its static type contract",
                });
                transport::encode(&envelope, 3)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::Variant;
    const SITE: Span = Span { start: 0, end: 0 };
    fn script(_: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        panic!("a component must never execute its script")
    }
    fn echo(machine: &mut Machine<'_>, frame: &mut Frame) -> Outcome {
        let v = machine.load(frame, 0, SITE)?;
        Ok(Flow::Return(machine.variant(
            "result",
            "Ok",
            vec![("value", v)],
            SITE,
        )?))
    }
    fn broken(machine: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        Ok(Flow::Return(machine.boolean(true, SITE)?))
    }
    fn trap(_: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        Err(Diagnostic::new("E9999", "source body trap", SITE).into())
    }
    static TYPES: &[DataType] = &[
        DataType::Int,
        DataType::Enum {
            runtime_name: "result",
            variants: &[
                Variant {
                    name: "Ok",
                    fields: &[Field {
                        name: "value",
                        type_id: 0,
                    }],
                },
                Variant {
                    name: "Err",
                    fields: &[Field {
                        name: "error",
                        type_id: 2,
                    }],
                },
            ],
        },
        DataType::Text,
    ];
    static PROGRAM: Program = Program {
        abi: 2,
        entry: 0,
        sources: &[Source {
            path: "component.origin",
            text: "// test body",
        }],
        functions: &[
            Function {
                kind: Kind::Script,
                name: "script",
                slots: &[],
                parameters: &[],
                captures: &[],
                entry_only: false,
                body: script,
                span: SITE,
            },
            Function {
                kind: Kind::Named,
                name: "init",
                slots: &[Slot { name: "value" }],
                parameters: &[0],
                captures: &[],
                entry_only: false,
                body: echo,
                span: SITE,
            },
            Function {
                kind: Kind::Named,
                name: "broken",
                slots: &[Slot { name: "value" }],
                parameters: &[0],
                captures: &[],
                entry_only: false,
                body: broken,
                span: SITE,
            },
            Function {
                kind: Kind::Named,
                name: "trap",
                slots: &[Slot { name: "value" }],
                parameters: &[0],
                captures: &[],
                entry_only: false,
                body: trap,
                span: SITE,
            },
        ],
        script: 0,
    };
    pub(super) static BUNDLE: Bundle = Bundle {
        program: &PROGRAM,
        types: TYPES,
        exports: &[Export {
            role: Role::Init,
            function: 1,
            parameters: &[0],
            result: 1,
            span: SITE,
        }],
    };
    static BROKEN: Bundle = Bundle {
        program: &PROGRAM,
        types: TYPES,
        exports: &[Export {
            role: Role::Init,
            function: 2,
            parameters: &[0],
            result: 1,
            span: SITE,
        }],
    };
    static TRAP: Bundle = Bundle {
        program: &PROGRAM,
        types: TYPES,
        exports: &[Export {
            role: Role::Init,
            function: 3,
            parameters: &[0],
            result: 1,
            span: SITE,
        }],
    };
    pub(super) fn packet(value: &str) -> Vec<u8> {
        format!(r#"{{"schema_version":"origin.component-invoke/0.1","role":"init","arguments":[{value}]}}"#).into_bytes()
    }
    fn observe(bundle: &'static Bundle, bytes: &[u8]) -> (u32, serde_json::Value) {
        let (status, raw) = invoke(bundle, bytes.to_vec());
        (status, serde_json::from_slice(&raw).unwrap())
    }
    #[test]
    fn checked_entry_preserves_int64_and_discloses_exact_import_work() {
        for int in [i64::MIN, i64::MAX, 9_007_199_254_740_993] {
            let (status, value) = observe(&BUNDLE, &packet(&format!("\"{int}\"")));
            assert_eq!(status, 0);
            assert_eq!(value["value"], int.to_string());
            assert_eq!(
                value["bridge"],
                serde_json::json!({"admitted_nodes":"1","materialized_nodes":"1","encoded_nodes":"1","invocations":"1","input_value_work":"32"})
            );
            assert_eq!(value["metrics"]["steps"], "0");
            assert_eq!(value["metrics"]["named_calls"], "1");
            // Input Int32 + callee name4 + actual load32 + result enum77.
            assert_eq!(value["metrics"]["value_work"], "145");
            assert_eq!(value["frames"]["peak_slots"], "1");
            assert!(value["diagnostics"].as_array().unwrap().is_empty());
            assert!(value["io"]["events"].as_array().unwrap().is_empty());
        }
    }
    #[test]
    fn malformed_data_never_enters_core_or_fabricates_observations() {
        for input in [packet("1"),packet("\"01\""),packet("\"-0\""),packet("\"+1\""),packet("\"9223372036854775808\""),packet("\"1\\n\""),packet("null"),packet("{}"),br#"{"schema_version":"origin.component-invoke/0.1","role":"init","role":"view","arguments":["1"]}"#.to_vec(),br#"{"schema_version":"origin.component-invoke/0.1","role":"init","arguments":["1"],"function":"1"}"#.to_vec()] {
            let(status,value)=observe(&BUNDLE,&input);assert_eq!(status,2);
            assert_eq!(value["status"],"invalid_request");assert!(value["metrics"].is_null());assert!(value["frames"].is_null());assert!(value["io"].is_null());
            assert_eq!(value["bridge"]["invocations"],"0");assert_eq!(value["bridge"]["admitted_nodes"],"0");
        }
    }
    #[test]
    fn source_trap_and_backend_type_failure_remain_distinct() {
        let (status, value) = observe(&TRAP, &packet("\"1\""));
        assert_eq!(status, 1);
        assert_eq!(value["stage"], "invocation");
        assert_eq!(value["diagnostics"][0]["code"], "E9999");
        assert_eq!(value["path"], "component.origin");
        assert_eq!(value["bridge"]["invocations"], "1");
        let (status, value) = observe(&BROKEN, &packet("\"1\""));
        assert_eq!(status, 3);
        assert_eq!(value["status"], "backend_error");
        assert!(value["value"].is_null());
        assert!(value["diagnostics"].as_array().unwrap().is_empty());
    }
    #[test]
    fn real_materialization_budget_failure_keeps_consumed_work_and_never_calls_body() {
        let mut types = Vec::new();
        for index in 0..63 {
            types.push(DataType::Record {
                runtime_name: "P",
                fields: Box::leak(
                    vec![Field {
                        name: "child",
                        type_id: index + 1,
                    }]
                    .into_boxed_slice(),
                ),
            });
        }
        types.push(DataType::Text);
        types.push(DataType::Enum {
            runtime_name: "result",
            variants: Box::leak(
                vec![
                    Variant {
                        name: "Ok",
                        fields: &[Field {
                            name: "value",
                            type_id: 0,
                        }],
                    },
                    Variant {
                        name: "Err",
                        fields: &[Field {
                            name: "error",
                            type_id: 63,
                        }],
                    },
                ]
                .into_boxed_slice(),
            ),
        });
        let types = Box::leak(types.into_boxed_slice());
        let bundle = Box::leak(Box::new(Bundle {
            program: &PROGRAM,
            types,
            exports: Box::leak(
                vec![Export {
                    role: Role::Init,
                    function: 1,
                    parameters: &[0],
                    result: 64,
                    span: SITE,
                }]
                .into_boxed_slice(),
            ),
        }));
        let mut input = format!("\"{}\"", "x".repeat(OUTPUT_LIMIT));
        for _ in 0..63 {
            input = format!(r#"{{"child":{input}}}"#);
        }
        let (status, value) = observe(bundle, &packet(&input));
        assert_eq!(status, 1);
        assert_eq!(value["stage"], "input_materialization");
        assert_eq!(value["diagnostics"][0]["code"], "E0313");
        assert_eq!(value["bridge"]["admitted_nodes"], "64");
        assert_eq!(value["bridge"]["materialized_nodes"], "63");
        assert_eq!(value["bridge"]["invocations"], "0");
        assert_eq!(
            value["bridge"]["input_value_work"],
            value["metrics"]["value_work"]
        );
        assert_eq!(value["metrics"]["named_calls"], "0");
        assert_eq!(value["metrics"]["steps"], "0");
        assert_eq!(value["frames"]["peak_slots"], "0");
    }
    #[test]
    fn recursive_enum_wire_accepts_64_language_levels_then_rejects_65() {
        static RECURSIVE: &[DataType] = &[DataType::Enum {
            runtime_name: "E",
            variants: &[
                Variant {
                    name: "End",
                    fields: &[],
                },
                Variant {
                    name: "Next",
                    fields: &[Field {
                        name: "next",
                        type_id: 0,
                    }],
                },
            ],
        }];
        let mut text = r#"{"variant":"End","fields":{}}"#.to_string();
        for _ in 0..63 {
            text = format!(r#"{{"variant":"Next","fields":{{"next":{text}}}}}"#);
        }
        use de::DeserializeSeed;
        for (extra, valid) in [(false, true), (true, false)] {
            let text = if extra {
                format!(r#"{{"variant":"Next","fields":{{"next":{text}}}}}"#)
            } else {
                text.clone()
            };
            let mut decoder = serde_json::Deserializer::from_str(&text);
            decoder.disable_recursion_limit();
            let mut wire_nodes = 0;
            let data = Seed {
                nodes: &mut wire_nodes,
                depth: 0,
            }
            .deserialize(&mut decoder)
            .unwrap();
            decoder.end().unwrap();
            assert_eq!(validate(RECURSIVE, 0, &data, 0, &mut 0).is_ok(), valid);
        }
    }
    #[test]
    fn nominal_fields_duplicates_and_literal_unicode_text_are_checked() {
        static RECORD: &[DataType] = &[
            DataType::Text,
            DataType::Record {
                runtime_name: "P",
                fields: &[Field {
                    name: "text",
                    type_id: 0,
                }],
            },
        ];
        use de::DeserializeSeed;
        for (text, valid) in [
            (r#"{"text":"বাংলা <img src=x onerror=alert(1)>"}"#, true),
            (r#"{"text":"a","text":"b"}"#, false),
            (r#"{"text":"a","other":"b"}"#, false),
            (r#"{"text":"\ud800"}"#, false),
        ] {
            let mut decoder = serde_json::Deserializer::from_str(text);
            let mut nodes = 0;
            let decoded = Seed {
                nodes: &mut nodes,
                depth: 0,
            }
            .deserialize(&mut decoder);
            let accepted = decoded.is_ok_and(|v| validate(RECORD, 1, &v, 0, &mut 0).is_ok());
            assert_eq!(accepted, valid);
        }
    }
}
