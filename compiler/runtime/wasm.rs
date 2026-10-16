//! Single-attempt owned mailbox and a distinct, integer-lossless result codec.
//! No mailbox guard or borrowed request survives an execution/host import.
use crate::{
    execution::Metrics,
    host_io::IoReport,
    ir::{VmLimits, VmStats},
    native_runtime::{self, Program},
    virtual_io::{self, Snapshot},
    wasm::{HOST_ABI, RESPONSE_BYTES, RESULT_SCHEMA, RUNTIME_ABI},
};
use serde::{Serialize, Serializer, ser::*};
use std::{io, sync::Mutex};

pub const OK: u32 = 0;
pub const PROGRAM_ERROR: u32 = 1;
pub const CONFIGURATION_ERROR: u32 = 2;
pub const TRANSPORT_ERROR: u32 = 3;

enum Response {
    Owned(Vec<u8>),
    Static(&'static [u8]),
}
impl Response {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            Self::Static(bytes) => bytes,
        }
    }
}
enum State {
    Fresh,
    Input(Vec<u8>),
    Running,
    Done(Response),
}
pub struct Mailbox {
    state: Mutex<State>,
}
impl Default for Mailbox {
    fn default() -> Self {
        Self::new()
    }
}
impl Mailbox {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(State::Fresh),
        }
    }

    /// Invalid calls allocate nothing and preserve accepted input or response.
    pub fn request_begin(&self, length: u32) -> u32 {
        if u64::from(length) > virtual_io::REQUEST_BYTES as u64 {
            return TRANSPORT_ERROR;
        }
        let Ok(mut state) = self.state.try_lock() else {
            return TRANSPORT_ERROR;
        };
        if !matches!(*state, State::Fresh) {
            return TRANSPORT_ERROR;
        }
        let mut bytes = Vec::new();
        if bytes.try_reserve_exact(length as usize).is_err() {
            return TRANSPORT_ERROR;
        }
        bytes.resize(length as usize, 0);
        *state = State::Input(bytes);
        OK
    }
    /// The host fills only the owned, initialized request allocation.
    pub fn request_ptr(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Input(bytes) if !bytes.is_empty() => bytes.as_ptr() as usize as u32,
            _ => 0,
        }
    }
    pub fn response_ptr(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Done(response) => response.bytes().as_ptr() as usize as u32,
            _ => 0,
        }
    }
    pub fn response_len(&self) -> u32 {
        let Ok(state) = self.state.try_lock() else {
            return 0;
        };
        match &*state {
            State::Done(response) => response.bytes().len() as u32,
            _ => 0,
        }
    }
    pub fn run(&self, program: &'static Program) -> u32 {
        let request = {
            let Ok(mut state) = self.state.try_lock() else {
                return TRANSPORT_ERROR;
            };
            if !matches!(*state, State::Input(_)) {
                return TRANSPORT_ERROR;
            }
            let State::Input(request) = std::mem::replace(&mut *state, State::Running) else {
                unreachable!()
            };
            request
        };
        let configured = virtual_io::decode(&request);
        // Seed decoding owns all admitted data; do not retain the 18 MiB input.
        drop(request);
        let (status, response) = match configured {
            Err(error) => {
                let message = error.to_string();
                encode(
                    &Envelope::failure("configuration_error", "configuration", &message),
                    RESPONSE_BYTES,
                    CONFIGURATION_ERROR,
                )
            }
            Ok(mut configuration) => {
                let measured =
                    native_runtime::run(program, &mut configuration.host, VmLimits::default());
                let report = configuration.host.report();
                let snapshot = virtual_io::snapshot(&configuration.volume);
                let (status, source_schema_version, result) = match &measured.result {
                    Ok(output) => (
                        OK,
                        crate::protocol::EXECUTION_SCHEMA,
                        SourceResult::Success(Success {
                            output,
                            io: report,
                            virtual_io: snapshot,
                            metrics: &measured.metrics,
                        }),
                    ),
                    Err(error) => {
                        let source = program
                            .sources
                            .iter()
                            .find(|s| s.path == error.path)
                            .map_or("", |s| s.text);
                        let d = &error.diagnostic;
                        let (line, column) = crate::diagnostic::position(source, d.span.start);
                        (
                            PROGRAM_ERROR,
                            crate::protocol::DIAGNOSTICS_SCHEMA,
                            SourceResult::Failure(Failure {
                                path: &error.path,
                                diagnostics: [SourceDiagnostic {
                                    severity: "error",
                                    code: &d.code,
                                    message: &d.message,
                                    span: d.span,
                                    line,
                                    column,
                                    help: &d.help,
                                }],
                                io: report,
                                virtual_io: snapshot,
                                metrics: &measured.metrics,
                            }),
                        )
                    }
                };
                let envelope = Envelope {
                    schema_version: RESULT_SCHEMA,
                    host_abi: HOST_ABI,
                    runtime_abi: RUNTIME_ABI,
                    integer_encoding: "canonical_decimal_strings",
                    status: if status == OK { "ok" } else { "program_error" },
                    source_schema_version: Some(source_schema_version),
                    result: Some(result),
                    frames: Some(&measured.frames),
                    error: None,
                };
                encode(&envelope, RESPONSE_BYTES, status)
            }
        };
        // Reentrant queries never keep guards. A trap/panic deliberately leaves
        // Running and provides no fabricated final report or resource closes.
        let Ok(mut state) = self.state.try_lock() else {
            return TRANSPORT_ERROR;
        };
        *state = State::Done(response);
        status
    }
}

#[derive(Serialize)]
struct Envelope<'a> {
    schema_version: &'static str,
    host_abi: &'static str,
    runtime_abi: &'static str,
    integer_encoding: &'static str,
    status: &'static str,
    source_schema_version: Option<&'static str>,
    result: Option<SourceResult<'a>>,
    frames: Option<&'a VmStats>,
    error: Option<TransportError<'a>>,
}
impl<'a> Envelope<'a> {
    fn failure(status: &'static str, kind: &'static str, message: &'a str) -> Self {
        Self {
            schema_version: RESULT_SCHEMA,
            host_abi: HOST_ABI,
            runtime_abi: RUNTIME_ABI,
            integer_encoding: "canonical_decimal_strings",
            status,
            source_schema_version: None,
            result: None,
            frames: None,
            error: Some(TransportError { kind, message }),
        }
    }
}
#[derive(Serialize)]
struct TransportError<'a> {
    kind: &'static str,
    message: &'a str,
}
#[derive(Serialize)]
#[serde(untagged)]
enum SourceResult<'a> {
    Success(Success<'a>),
    Failure(Failure<'a>),
}
#[derive(Serialize)]
struct Success<'a> {
    output: &'a [String],
    io: &'a IoReport,
    virtual_io: Snapshot,
    metrics: &'a Metrics,
}
#[derive(Serialize)]
struct Failure<'a> {
    path: &'a str,
    diagnostics: [SourceDiagnostic<'a>; 1],
    io: &'a IoReport,
    virtual_io: Snapshot,
    metrics: &'a Metrics,
}
#[derive(Serialize)]
struct SourceDiagnostic<'a> {
    severity: &'static str,
    code: &'a str,
    message: &'a str,
    span: crate::diagnostic::Span,
    line: usize,
    column: usize,
    help: &'a Option<String>,
}

const RESPONSE_FAILURE: &[u8] = br#"{"schema_version":"origin.wasm-result/0.1","host_abi":"origin.wasm-host/1","runtime_abi":"origin.native-runtime/2","integer_encoding":"canonical_decimal_strings","status":"transport_error","source_schema_version":null,"result":null,"frames":null,"error":{"kind":"response_capacity","message":"cannot encode bounded response; program effects may already have occurred and final observation is unavailable"}}"#;
pub(crate) struct Bounded {
    pub(crate) bytes: Vec<u8>,
    pub(crate) limit: usize,
}
impl io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(required) = self
            .bytes
            .len()
            .checked_add(bytes.len())
            .filter(|n| *n <= self.limit)
        else {
            return Err(io::Error::other("Wasm response capacity exceeded"));
        };
        if required > self.bytes.capacity() {
            // Retain geometric growth without asking Vec to double beyond the
            // payload cap. Allocator bookkeeping is outside this byte bound.
            let capacity = self
                .bytes
                .capacity()
                .saturating_mul(2)
                .max(256)
                .min(self.limit)
                .max(required);
            self.bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .map_err(|_| io::Error::other("cannot reserve Wasm response"))?;
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn encode(value: &impl Serialize, limit: usize, status: u32) -> (u32, Response) {
    let mut output = Bounded {
        bytes: Vec::new(),
        limit,
    };
    let result = Decimal(value).serialize(&mut serde_json::Serializer::new(&mut output));
    if result.is_err() {
        (TRANSPORT_ERROR, Response::Static(RESPONSE_FAILURE))
    } else {
        (status, Response::Owned(output.bytes))
    }
}

// Wrap the serializer, rather than building a second unbounded JSON value tree.
// Existing strongly typed reports retain their fields/enums/bools/nulls, while
// every integer (including nested OS codes and u64 nanoseconds) is lossless.
pub(crate) struct Decimal<'a, T: ?Sized>(pub(crate) &'a T);
impl<T: Serialize + ?Sized> Serialize for Decimal<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(DecimalSerializer(serializer))
    }
}
struct DecimalSerializer<S>(S);
struct Compound<C>(C);
macro_rules! integer {
    ($($method:ident($kind:ty)),* $(,)?) => { $(fn $method(self, value: $kind) -> Result<Self::Ok, Self::Error> { self.0.serialize_str(&value.to_string()) })* };
}
impl<S: Serializer> Serializer for DecimalSerializer<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = Compound<S::SerializeSeq>;
    type SerializeTuple = Compound<S::SerializeTuple>;
    type SerializeTupleStruct = Compound<S::SerializeTupleStruct>;
    type SerializeTupleVariant = Compound<S::SerializeTupleVariant>;
    type SerializeMap = Compound<S::SerializeMap>;
    type SerializeStruct = Compound<S::SerializeStruct>;
    type SerializeStructVariant = Compound<S::SerializeStructVariant>;
    integer!(
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128)
    );
    fn serialize_bool(self, v: bool) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_bool(v)
    }
    fn serialize_f32(self, _: f32) -> Result<Self::Ok, Self::Error> {
        Err(S::Error::custom(
            "floating data is outside the Wasm result contract",
        ))
    }
    fn serialize_f64(self, _: f64) -> Result<Self::Ok, Self::Error> {
        Err(S::Error::custom(
            "floating data is outside the Wasm result contract",
        ))
    }
    fn serialize_char(self, v: char) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_char(v)
    }
    fn serialize_str(self, v: &str) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_str(v)
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Self::Ok, Self::Error> {
        let mut seq = self.serialize_seq(Some(v.len()))?;
        for byte in v {
            seq.serialize_element(byte)?;
        }
        seq.end()
    }
    fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_none()
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_some(&Decimal(v))
    }
    fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit()
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit_struct(name)
    }
    fn serialize_unit_variant(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
    ) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_unit_variant(name, index, variant)
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        v: &T,
    ) -> Result<Self::Ok, Self::Error> {
        self.0.serialize_newtype_struct(name, &Decimal(v))
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        v: &T,
    ) -> Result<Self::Ok, Self::Error> {
        self.0
            .serialize_newtype_variant(name, index, variant, &Decimal(v))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        self.0.serialize_seq(len).map(Compound)
    }
    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        self.0.serialize_tuple(len).map(Compound)
    }
    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        self.0.serialize_tuple_struct(name, len).map(Compound)
    }
    fn serialize_tuple_variant(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        self.0
            .serialize_tuple_variant(name, index, variant, len)
            .map(Compound)
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        self.0.serialize_map(len).map(Compound)
    }
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        self.0.serialize_struct(name, len).map(Compound)
    }
    fn serialize_struct_variant(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        self.0
            .serialize_struct_variant(name, index, variant, len)
            .map(Compound)
    }
    fn is_human_readable(&self) -> bool {
        self.0.is_human_readable()
    }
}
macro_rules! sequence {
    ($trait:ident, $method:ident) => {
        impl<C: $trait> $trait for Compound<C> {
            type Ok = C::Ok;
            type Error = C::Error;
            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
                self.0.$method(&Decimal(value))
            }
            fn end(self) -> Result<Self::Ok, Self::Error> {
                self.0.end()
            }
        }
    };
}
sequence!(SerializeSeq, serialize_element);
sequence!(SerializeTuple, serialize_element);
sequence!(SerializeTupleStruct, serialize_field);
sequence!(SerializeTupleVariant, serialize_field);
impl<C: SerializeMap> SerializeMap for Compound<C> {
    type Ok = C::Ok;
    type Error = C::Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.0.serialize_key(&Decimal(key))
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.0.serialize_value(&Decimal(value))
    }
    fn end(self) -> Result<Self::Ok, Self::Error> {
        self.0.end()
    }
}
macro_rules! structure {
    ($trait:ident) => {
        impl<C: $trait> $trait for Compound<C> {
            type Ok = C::Ok;
            type Error = C::Error;
            fn serialize_field<T: Serialize + ?Sized>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<(), Self::Error> {
                self.0.serialize_field(key, &Decimal(value))
            }
            fn skip_field(&mut self, key: &'static str) -> Result<(), Self::Error> {
                self.0.skip_field(key)
            }
            fn end(self) -> Result<Self::Ok, Self::Error> {
                self.0.end()
            }
        }
    };
}
structure!(SerializeStruct);
structure!(SerializeStructVariant);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diagnostic::Span,
        native_runtime::{Flow, Frame, Function, Intrinsic, Kind, Machine, Outcome, Source},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    const SITE: Span = Span { start: 5, end: 18 };
    const CONFIG: &[u8] = br#"{"schema_version":"origin.virtual-io/0.1","directories":[],"files":[],"read_root":null,"create_root":null,"policy":"ambient_compatible"}"#;
    static REJECTED_CALLS: AtomicUsize = AtomicUsize::new(0);
    fn body(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        let n = m.int(42, SITE)?;
        m.intrinsic(Intrinsic::Print, vec![n], SITE)?;
        Ok(Flow::Next)
    }
    fn failure(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        let no = m.boolean(false, SITE)?;
        m.intrinsic(Intrinsic::Assert, vec![no], SITE)?;
        Ok(Flow::Next)
    }
    static PROGRAM: Program = Program {
        abi: 2,
        entry: 0,
        script: 0,
        sources: &[Source {
            path: "🧪.origin",
            text: "🧪\nassert(false);",
        }],
        functions: &[Function {
            kind: Kind::Script,
            name: "<script>",
            slots: &[],
            parameters: &[],
            captures: &[],
            entry_only: false,
            body,
            span: SITE,
        }],
    };
    static FAILURE: Program = Program {
        abi: 2,
        entry: 0,
        script: 0,
        sources: &[Source {
            path: "🧪.origin",
            text: "🧪\nassert(false);",
        }],
        functions: &[Function {
            kind: Kind::Script,
            name: "<script>",
            slots: &[],
            parameters: &[],
            captures: &[],
            entry_only: false,
            body: failure,
            span: SITE,
        }],
    };
    fn forbidden(_: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        REJECTED_CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(Flow::Next)
    }
    static FORBIDDEN: Program = Program {
        abi: 2,
        entry: 0,
        script: 0,
        sources: &[Source {
            path: "forbidden.origin",
            text: "",
        }],
        functions: &[Function {
            kind: Kind::Script,
            name: "<script>",
            slots: &[],
            parameters: &[],
            captures: &[],
            entry_only: false,
            body: forbidden,
            span: SITE,
        }],
    };
    fn fill(mailbox: &Mailbox, input: &[u8]) {
        assert_eq!(mailbox.request_begin(input.len() as u32), OK);
        let mut state = mailbox.state.try_lock().unwrap();
        let State::Input(bytes) = &mut *state else {
            panic!("missing accepted allocation")
        };
        assert!(bytes.iter().all(|byte| *byte == 0));
        bytes.copy_from_slice(input);
    }
    fn response(mailbox: &Mailbox) -> serde_json::Value {
        let state = mailbox.state.try_lock().unwrap();
        let State::Done(response) = &*state else {
            panic!("no completed response")
        };
        serde_json::from_slice(response.bytes()).unwrap()
    }
    fn no_numbers(value: &serde_json::Value) {
        match value {
            serde_json::Value::Number(_) => panic!("integer-lossless result contains JSON number"),
            serde_json::Value::Array(items) => items.iter().for_each(no_numbers),
            serde_json::Value::Object(fields) => fields.values().for_each(no_numbers),
            _ => {}
        }
    }
    #[test]
    fn invalid_calls_preserve_owned_zeroed_input_and_the_final_observation() {
        let mailbox = Mailbox::new();
        assert_eq!(mailbox.run(&PROGRAM), TRANSPORT_ERROR);
        assert_eq!(mailbox.request_begin(u32::MAX), TRANSPORT_ERROR);
        assert!(matches!(*mailbox.state.lock().unwrap(), State::Fresh));
        assert_eq!(mailbox.request_ptr(), 0);
        assert_eq!(mailbox.response_len(), 0);
        fill(&mailbox, CONFIG);
        assert_eq!(mailbox.request_begin(0), TRANSPORT_ERROR);
        assert_eq!(mailbox.request_begin(u32::MAX), TRANSPORT_ERROR);
        assert_eq!(mailbox.run(&PROGRAM), OK);
        let actual = response(&mailbox);
        assert_eq!(
            actual["source_schema_version"],
            crate::protocol::EXECUTION_SCHEMA
        );
        assert_eq!(actual["result"]["output"], serde_json::json!(["42"]));
        assert_eq!(
            actual["result"]["io"]["scoped_boundary"],
            "virtual_directories"
        );
        assert_eq!(actual["result"]["io"]["bytes_written"], "0");
        assert_eq!(
            actual["result"]["virtual_io"]["files"],
            serde_json::json!([])
        );
        assert_eq!(actual["frames"]["live_slot_limit"], "65536");
        assert_eq!(actual["frames"]["peak_slots"], "0");
        no_numbers(&actual);
        let length = mailbox.response_len();
        assert!(length > 0);
        assert_eq!(mailbox.request_ptr(), 0);
        for _ in 0..3 {
            assert_eq!(mailbox.run(&FAILURE), TRANSPORT_ERROR);
            assert_eq!(mailbox.request_begin(1024), TRANSPORT_ERROR);
            assert_eq!(mailbox.response_len(), length);
            assert_eq!(response(&mailbox), actual);
        }
    }
    #[test]
    fn configuration_rejection_consumes_attempt_without_program_or_phantom_observation() {
        let mailbox = Mailbox::new();
        fill(&mailbox, b"{\"schema_version\":\"wrong\"}");
        assert_eq!(mailbox.run(&FORBIDDEN), CONFIGURATION_ERROR);
        assert_eq!(REJECTED_CALLS.load(Ordering::SeqCst), 0);
        let actual = response(&mailbox);
        assert_eq!(actual["status"], "configuration_error");
        for field in ["result", "frames", "source_schema_version"] {
            assert!(actual[field].is_null());
        }
        assert_eq!(actual["error"]["kind"], "configuration");
        assert_eq!(mailbox.request_begin(CONFIG.len() as u32), TRANSPORT_ERROR);
        assert_eq!(mailbox.run(&PROGRAM), TRANSPORT_ERROR);
        assert_eq!(response(&mailbox), actual);
    }
    #[test]
    fn source_diagnostics_keep_unicode_position_spans_and_typed_reports() {
        let mailbox = Mailbox::new();
        fill(&mailbox, CONFIG);
        assert_eq!(mailbox.run(&FAILURE), PROGRAM_ERROR);
        let actual = response(&mailbox);
        assert_eq!(
            actual["source_schema_version"],
            crate::protocol::DIAGNOSTICS_SCHEMA
        );
        let result = &actual["result"];
        assert_eq!(result["path"], "🧪.origin");
        assert_eq!(result["diagnostics"][0]["code"], "E0316");
        assert_eq!(
            result["diagnostics"][0]["span"],
            serde_json::json!({"start":"5","end":"18"})
        );
        assert_eq!(result["diagnostics"][0]["line"], "2");
        assert_eq!(result["diagnostics"][0]["column"], "1");
        assert!(result["diagnostics"][0]["help"].is_null());
        assert!(actual["error"].is_null());
        no_numbers(&actual);
    }
    static REENTRANT: Mailbox = Mailbox::new();
    fn reentrant(_: &mut Machine<'_>, _: &mut Frame) -> Outcome {
        assert!(matches!(
            *REENTRANT.state.try_lock().unwrap(),
            State::Running
        ));
        assert_eq!(REENTRANT.request_begin(1), TRANSPORT_ERROR);
        assert_eq!(REENTRANT.run(&PROGRAM), TRANSPORT_ERROR);
        assert_eq!(REENTRANT.request_ptr(), 0);
        assert_eq!(REENTRANT.response_len(), 0);
        Ok(Flow::Next)
    }
    static REENTRANT_PROGRAM: Program = Program {
        abi: 2,
        entry: 0,
        script: 0,
        sources: &[Source {
            path: "reentrant.origin",
            text: "",
        }],
        functions: &[Function {
            kind: Kind::Script,
            name: "<script>",
            slots: &[],
            parameters: &[],
            captures: &[],
            entry_only: false,
            body: reentrant,
            span: SITE,
        }],
    };
    #[test]
    fn execution_reentry_holds_no_mailbox_guard_and_cannot_reset_budgets() {
        fill(&REENTRANT, CONFIG);
        assert_eq!(REENTRANT.run(&REENTRANT_PROGRAM), OK);
        assert_eq!(response(&REENTRANT)["status"], "ok");
    }
    #[test]
    fn direct_integer_codec_is_lossless_nested_and_bounded_after_json_escaping() {
        #[derive(Serialize)]
        struct Nested {
            signed: i64,
            unsigned: u64,
            values: Vec<Option<u32>>,
            flag: bool,
            text: &'static str,
        }
        let value = Nested {
            signed: i64::MIN,
            unsigned: u64::MAX,
            values: vec![Some(u32::MAX), None],
            flag: true,
            text: "\u{0001}\"🧪",
        };
        let (status, encoded) = encode(&value, 1024, OK);
        assert_eq!(status, OK);
        let actual: serde_json::Value = serde_json::from_slice(encoded.bytes()).unwrap();
        assert_eq!(
            actual,
            serde_json::json!({"signed":"-9223372036854775808","unsigned":"18446744073709551615","values":["4294967295",null],"flag":true,"text":"\u{0001}\"🧪"})
        );
        let exact = encoded.bytes().len();
        assert_eq!(encode(&value, exact, OK).0, OK);
        let (status, rejected) = encode(&value, exact - 1, OK);
        assert_eq!(status, TRANSPORT_ERROR);
        let fallback: serde_json::Value = serde_json::from_slice(rejected.bytes()).unwrap();
        assert_eq!(fallback["error"]["kind"], "response_capacity");
        assert!(fallback["result"].is_null());
        assert!(fallback["frames"].is_null());
        assert!(matches!(rejected, Response::Static(_)));
        assert_eq!(encode(&1.5_f64, 1024, OK).0, TRANSPORT_ERROR);
    }
}
