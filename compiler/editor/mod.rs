//! Experimental sequential LSP adapter. Compiler-owned immutable snapshots
//! remain authoritative; this module owns versioned editor buffers and transport.
pub mod navigation;
pub mod positions;
pub mod transport;
pub mod uri;

use crate::{
    diagnostic::{Diagnostic, Span},
    project::{self, ProjectCompilation, ProjectRenameRequest},
    protocol,
    semantic::{Symbol, SymbolKind},
};
use navigation::Target;
use positions::{Encoding, LineIndex, Position, Range};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

const SOURCE_LIMIT: usize = 1_048_576;
const BUFFER_LIMIT: usize = 4 * SOURCE_LIMIT;

struct Fault {
    code: i32,
    message: String,
}
impl Fault {
    fn params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
        }
    }
    fn failed(message: impl Into<String>) -> Self {
        Self {
            code: -32803,
            message: message.into(),
        }
    }
}
type Reply<T> = Result<T, Fault>;
fn field<'a>(value: &'a Value, name: &str) -> Reply<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| Fault::params(format!("missing/invalid {name}")))
}
fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Reply<T> {
    serde_json::from_value(value.clone()).map_err(|e| Fault::params(e.to_string()))
}
fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","method":method,"params":params})
}
fn response(id: Value, reply: Reply<Value>) -> Value {
    match reply {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(e) => json!({"jsonrpc":"2.0","id":id,"error":{"code":e.code,"message":e.message}}),
    }
}

struct Document {
    uri: String,
    text: String,
    version: i32,
    synchronized: bool,
}

/// One explicit workspace and entry graph, without disk writes or program runs.
pub struct Session {
    root: Option<PathBuf>,
    entry: String,
    encoding: Encoding,
    documents: BTreeMap<String, Document>,
    published: BTreeSet<String>,
    document_changes: bool,
    diagnostic_versions: bool,
    shutdown: bool,
    exit: Option<u8>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            root: None,
            entry: "main.origin".into(),
            encoding: Encoding::Utf16,
            documents: BTreeMap::new(),
            published: BTreeSet::new(),
            document_changes: false,
            diagnostic_versions: false,
            shutdown: false,
            exit: None,
        }
    }
}
impl Session {
    pub fn exit_code(&self) -> Option<u8> {
        self.exit
    }
    /// Processes a complete JSON-RPC object. Returned messages preserve order.
    pub fn handle(&mut self, message: Value) -> Vec<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str);
        if !message.is_object()
            || message["jsonrpc"] != "2.0"
            || method.is_none()
            || id.as_ref().is_some_and(|v| {
                !v.is_string() && v.as_i64().is_none_or(|n| i32::try_from(n).is_err())
            })
        {
            return vec![response(
                Value::Null,
                Err(Fault {
                    code: -32600,
                    message: "invalid JSON-RPC request".into(),
                }),
            )];
        }
        let method = method.expect("validated method");
        let params = &message["params"];
        if method == "exit" && id.is_none() {
            self.exit = Some(if self.shutdown { 0 } else { 1 });
            return Vec::new();
        }
        if let Some(id) = id {
            let result = if method == "initialize" && self.root.is_none() && !self.shutdown {
                self.initialize(params)
            } else if self.root.is_none() {
                Err(Fault {
                    code: -32002,
                    message: "server is not initialized".into(),
                })
            } else if self.shutdown || method == "initialize" {
                Err(Fault {
                    code: -32600,
                    message: "invalid server lifecycle request".into(),
                })
            } else if method == "shutdown" {
                self.shutdown = true;
                Ok(Value::Null)
            } else {
                self.request(method, params)
            };
            return vec![response(id, result)];
        }
        if self.root.is_none() || self.shutdown {
            return Vec::new();
        }
        let mut output = Vec::new();
        let change = match method {
            "initialized" | "textDocument/didSave" | "workspace/didChangeWatchedFiles" => Ok(true),
            "textDocument/didOpen" => self.open(params).map(|_| true),
            "textDocument/didChange" => self.change(params).map(|_| true),
            "textDocument/didClose" => self.close(params).map(|_| true),
            _ => Ok(false),
        };
        match change {
            Ok(true) => output.extend(self.diagnostics()),
            Ok(false) => {}
            Err(e) => {
                output.push(notification(
                    "window/logMessage",
                    json!({"type":1,"message":e.message}),
                ));
                output.extend(self.diagnostics());
            }
        }
        output
    }
    fn initialize(&mut self, params: &Value) -> Reply<Value> {
        let root_uri = params
            .get("rootUri")
            .and_then(Value::as_str)
            .or_else(|| params["workspaceFolders"].as_array()?.first()?["uri"].as_str())
            .ok_or_else(|| Fault::params("a local workspace rootUri is required"))?;
        let root = fs::canonicalize(uri::to_path(root_uri).map_err(Fault::params)?)
            .map_err(|e| Fault::params(format!("cannot resolve workspace root: {e}")))?;
        if !root.is_dir() {
            return Err(Fault::params("workspace root is not a directory"));
        }
        let entry = match &params["initializationOptions"]["entry"] {
            Value::Null => "main.origin",
            Value::String(value) => value,
            _ => return Err(Fault::params("entry must be a string")),
        };
        crate::analysis::module_path(entry).map_err(Fault::params)?;
        self.encoding = params["capabilities"]["general"]["positionEncodings"]
            .as_array()
            .and_then(|list| {
                list.iter().find_map(|v| match v.as_str() {
                    Some("utf-8") => Some(Encoding::Utf8),
                    Some("utf-16") => Some(Encoding::Utf16),
                    Some("utf-32") => Some(Encoding::Utf32),
                    _ => None,
                })
            })
            .unwrap_or(Encoding::Utf16);
        self.document_changes =
            params["capabilities"]["workspace"]["workspaceEdit"]["documentChanges"] == true;
        self.diagnostic_versions =
            params["capabilities"]["textDocument"]["publishDiagnostics"]["versionSupport"] == true;
        self.entry = entry.into();
        self.root = Some(root);
        Ok(
            json!({"serverInfo":{"name":"ORIGIN","version":env!("CARGO_PKG_VERSION")},"capabilities":{
                "positionEncoding":self.encoding.name(),"textDocumentSync":{"openClose":true,"change":2,"save":{"includeText":false}},
                "definitionProvider":true,"referencesProvider":true,"hoverProvider":true,"documentSymbolProvider":true,
                "documentFormattingProvider":true,"renameProvider":{"prepareProvider":true},
                "experimental":{"originVirtualDocument":true,"originEffects":true}
            }}),
        )
    }
    fn path(&self, params: &Value) -> Reply<String> {
        if let Some(module) = crate::stdlib::from_uri(field(&params["textDocument"], "uri")?) {
            return Ok(module.key.into());
        }
        uri::relative(
            self.root.as_ref().expect("initialized root"),
            field(&params["textDocument"], "uri")?,
        )
        .map_err(Fault::params)
    }
    fn key<'a>(&'a self, path: &'a str) -> &'a str {
        if self.documents.contains_key(path) {
            return path;
        }
        if cfg!(windows)
            && let Some(key) = self
                .documents
                .keys()
                .find(|key| key.eq_ignore_ascii_case(path))
        {
            return key;
        }
        path
    }
    fn document(&self, path: &str) -> Option<&Document> {
        self.documents.get(self.key(path))
    }
    fn uri(&self, path: &str) -> String {
        if let Some(module) = crate::stdlib::module(path) {
            return module.uri.into();
        }
        self.document(path).map_or_else(
            || {
                uri::from_path(&self.root.as_ref().expect("root").join(path))
                    .expect("validated workspace path")
            },
            |doc| doc.uri.clone(),
        )
    }
    fn capacity(&self, path: &str, size: usize) -> Reply<()> {
        let used: usize = self
            .documents
            .iter()
            .filter(|(p, _)| p.as_str() != self.key(path))
            .map(|(_, d)| d.text.len())
            .sum();
        if size > SOURCE_LIMIT || used.saturating_add(size) > BUFFER_LIMIT {
            return Err(Fault::params(
                "editor buffers exceed 1 MiB/file or 4 MiB/session limit",
            ));
        }
        Ok(())
    }
    fn open(&mut self, params: &Value) -> Reply<()> {
        let path = self.path(params)?;
        if crate::stdlib::module(&path).is_some() {
            return Err(Fault::params(
                "bundled standard-library documents are read-only",
            ));
        }
        if self.document(&path).is_some() {
            let key = self.key(&path).to_owned();
            self.documents
                .get_mut(&key)
                .expect("open document")
                .synchronized = false;
            return Err(Fault::params("document is already open"));
        }
        if self.documents.len() >= 64 {
            // No room to remember the new ownership event. Stop rather than
            // answer using disk text that the client now owns and may change.
            self.exit = Some(1);
            return Err(Fault::params(
                "editor buffer limit (64) reached; restart with fewer open documents",
            ));
        }
        let item = &params["textDocument"];
        let locator = field(item, "uri")?;
        let used: usize = self
            .documents
            .iter()
            .map(|(path, doc)| path.len() + doc.uri.len())
            .sum();
        if used
            .saturating_add(path.len())
            .saturating_add(locator.len())
            > crate::analysis::DOCUMENT_LOCATOR_BYTES
        {
            self.exit = Some(1);
            return Err(Fault::params(
                "editor locator budget (4 MiB) reached; restart with fewer open documents",
            ));
        }
        self.documents.insert(
            path.clone(),
            Document {
                uri: field(item, "uri")?.into(),
                text: String::new(),
                version: i32::MIN,
                synchronized: false,
            },
        );
        let version: i32 = decode(&item["version"])?;
        self.documents.get_mut(&path).expect("placeholder").version = version;
        let text = field(item, "text")?;
        self.capacity(&path, text.len())?;
        self.documents.insert(
            path,
            Document {
                uri: field(item, "uri")?.into(),
                text: text.into(),
                version,
                synchronized: true,
            },
        );
        Ok(())
    }
    fn change(&mut self, params: &Value) -> Reply<()> {
        let path = self.path(params)?;
        let key = self.key(&path).to_owned();
        let result = (|| {
            let doc = self
                .documents
                .get(&key)
                .ok_or_else(|| Fault::params("document is not open"))?;
            let version: i32 = decode(&params["textDocument"]["version"])?;
            if version <= doc.version {
                return Err(Fault::params(
                    "document version must increase; resend full text with a newer version",
                ));
            }
            let changes: Vec<Change> = decode(&params["contentChanges"])?;
            if changes.is_empty() {
                return Err(Fault::params("contentChanges cannot be empty"));
            }
            if changes.len() > 1024 {
                return Err(Fault::params(
                    "change batch exceeds 1024 edits; resend full text",
                ));
            }
            if !doc.synchronized && changes.first().is_some_and(|c| c.range.is_some()) {
                return Err(Fault::params(
                    "buffer is out of sync; resend full text with a newer version",
                ));
            }
            let mut text = doc.text.clone();
            let mut position_work = 0usize;
            for change in changes {
                if let Some(range) = change.range {
                    position_work += text.len();
                    if position_work > 16 * SOURCE_LIMIT {
                        return Err(Fault::params(
                            "change batch exceeds 16 MiB of position work; resend full text",
                        ));
                    }
                    let span = LineIndex::new(&text)
                        .span(range, self.encoding)
                        .map_err(Fault::params)?;
                    if change.range_length.is_some_and(|n| {
                        n as usize != LineIndex::units(&text[span.start..span.end], self.encoding)
                    }) {
                        return Err(Fault::params("rangeLength does not match replaced text"));
                    }
                    let size = text.len() - (span.end - span.start) + change.text.len();
                    self.capacity(&key, size)?;
                    text.replace_range(span.start..span.end, &change.text);
                } else {
                    self.capacity(&key, change.text.len())?;
                    text = change.text;
                }
            }
            Ok((text, version))
        })();
        match result {
            Ok((text, version)) => {
                let doc = self.documents.get_mut(&key).expect("open document");
                doc.text = text;
                doc.version = version;
                doc.synchronized = true;
                Ok(())
            }
            Err(error) => {
                if let Some(doc) = self.documents.get_mut(&key) {
                    doc.synchronized = false;
                }
                Err(error)
            }
        }
    }
    fn close(&mut self, params: &Value) -> Reply<()> {
        let path = self.path(params)?;
        let key = self.key(&path).to_owned();
        self.documents
            .remove(&key)
            .ok_or_else(|| Fault::params("document is not open"))?;
        Ok(())
    }
    fn overlays(&self) -> BTreeMap<String, String> {
        self.documents
            .iter()
            .map(|(p, d)| (p.clone(), d.text.clone()))
            .collect()
    }
    fn compile(&self) -> Reply<ProjectCompilation> {
        if self.documents.values().any(|d| !d.synchronized) {
            return Err(Fault::failed(
                "editor buffer is out of sync; resend full text with a newer version",
            ));
        }
        project::load_with_overlays(
            self.root.as_ref().expect("root"),
            &self.entry,
            &self.overlays(),
        )
        .map_err(|e| {
            Fault::failed(format!(
                "{}: {}: {}",
                e.path, e.diagnostic.code, e.diagnostic.message
            ))
        })
    }
    fn source(&self, path: &str) -> Reply<String> {
        if let Some(module) = crate::stdlib::module(path) {
            return Ok(module.source.into());
        }
        if let Some(doc) = self.document(path) {
            if !doc.synchronized {
                return Err(Fault::failed("editor buffer is out of sync"));
            }
            return Ok(doc.text.clone());
        }
        let root = self.root.as_ref().expect("root");
        let target = fs::canonicalize(root.join(path)).map_err(|e| Fault::failed(e.to_string()))?;
        if !target.starts_with(root) {
            return Err(Fault::params("canonical document escapes workspace root"));
        }
        let mut bytes = Vec::new();
        fs::File::open(target)
            .and_then(|f| f.take((SOURCE_LIMIT + 1) as u64).read_to_end(&mut bytes))
            .map_err(|e| Fault::failed(e.to_string()))?;
        if bytes.len() > SOURCE_LIMIT {
            return Err(Fault::failed("source exceeds 1 MiB limit"));
        }
        String::from_utf8(bytes).map_err(|e| Fault::failed(e.to_string()))
    }
    fn diagnostics(&mut self) -> Vec<Value> {
        let mut reports: BTreeMap<String, (String, Vec<Diagnostic>)> = BTreeMap::new();
        for (path, doc) in &self.documents {
            let errors = if !doc.synchronized {
                vec![Diagnostic::new(
                    "E0700",
                    "editor buffer is out of sync; resend full text with a newer version",
                    Span::new(0, 0),
                )]
            } else {
                crate::parse_recovering(&doc.text)
                    .map(|mut s| {
                        if s.diagnostics_truncated {
                            s.diagnostics.push(Diagnostic::new("E0701", "syntax recovery limit reached; further regions may not have been analyzed", Span::new(0, 0)));
                        }
                        s.diagnostics
                    })
                    .unwrap_or_else(|e| vec![e])
            };
            reports.insert(path.clone(), (doc.text.clone(), errors));
        }
        if self.documents.values().all(|doc| doc.synchronized)
            && let Err(error) = project::load_with_overlays(
                self.root.as_ref().expect("root"),
                &self.entry,
                &self.overlays(),
            )
        {
            let key = self.key(&error.path).to_owned();
            let report = reports.entry(key).or_insert((error.source, Vec::new()));
            if !report.1.contains(&error.diagnostic) {
                report.1.push(*error.diagnostic);
            }
        }
        for old in &self.published {
            reports.entry(old.clone()).or_default();
        }
        let mut output = Vec::new();
        let mut published = BTreeSet::new();
        for (path, (source, errors)) in reports {
            let index = LineIndex::new(&source);
            let diagnostics: Vec<_> = errors.iter().map(|e| json!({"range":index.range(e.span, self.encoding),"severity":1,"code":e.code,"source":"origin","message":e.message})).collect();
            if !diagnostics.is_empty() {
                published.insert(path.clone());
            }
            let mut params = json!({"uri":self.uri(&path),"diagnostics":diagnostics});
            if self.diagnostic_versions
                && let Some(doc) = self.document(&path)
            {
                params["version"] = json!(doc.version);
            }
            output.push(notification("textDocument/publishDiagnostics", params));
        }
        self.published = published;
        output
    }
    fn request(&self, method: &str, params: &Value) -> Reply<Value> {
        if method == "origin/effects" {
            if !params.as_object().is_some_and(|p| p.is_empty()) {
                return Err(Fault::params(
                    "origin/effects requires an empty parameter object",
                ));
            }
            return Ok(json!(self.compile()?.effects()));
        }
        if method == "origin/virtualDocument" {
            let module = crate::stdlib::from_uri(field(params, "uri")?)
                .ok_or_else(|| Fault::params("unknown virtual document"))?;
            return Ok(
                json!({"uri":module.uri,"languageId":"origin","text":module.source,"readOnly":true}),
            );
        }
        if !matches!(
            method,
            "textDocument/definition"
                | "textDocument/references"
                | "textDocument/hover"
                | "textDocument/documentSymbol"
                | "textDocument/formatting"
                | "textDocument/prepareRename"
                | "textDocument/rename"
        ) {
            return Err(Fault {
                code: -32601,
                message: format!("method is not supported: {method}"),
            });
        }
        let path = self.path(params)?;
        if method == "textDocument/formatting" {
            if crate::stdlib::module(&path).is_some() {
                return Err(Fault::failed(
                    "bundled standard-library documents are read-only",
                ));
            }
            if params["options"]["tabSize"] != 4 || params["options"]["insertSpaces"] != true {
                return Err(Fault::params(
                    "experimental formatter requires tabSize=4 and insertSpaces=true",
                ));
            }
            let source = self.source(&path)?;
            let preview = crate::format::format(&source)
                .map_err(|e| Fault::failed(format!("{}: {}", e.code, e.message)))?;
            return Ok(if preview.changed {
                json!([{"range":LineIndex::new(&source).range(Span::new(0, source.len()), self.encoding),"newText":preview.formatted_source}])
            } else {
                json!([])
            });
        }
        if method == "textDocument/documentSymbol" {
            return self.symbols(&path);
        }
        let project = self.compile()?;
        let path = project
            .modules()
            .keys()
            .find(|p| *p == &path || (cfg!(windows) && p.eq_ignore_ascii_case(&path)))
            .ok_or_else(|| Fault::failed("document is not reachable from configured entry"))?;
        let indices: BTreeMap<_, _> = project
            .modules()
            .iter()
            .map(|(p, m)| (p.as_str(), LineIndex::new(&m.syntax().source)))
            .collect();
        let byte = indices[path.as_str()]
            .offset(decode::<Position>(&params["position"])?, self.encoding)
            .map_err(Fault::params)?;
        if method == "textDocument/hover"
            && let Some(contract) = project.modules()[path]
                .semantic()
                .propagations
                .iter()
                .find(|p| p.operator.start <= byte && byte < p.operator.end)
        {
            let function = project.modules()[path]
                .semantic()
                .symbols
                .iter()
                .find(|s| s.id == contract.function)
                .map_or("?", |s| s.name.as_str());
            return Ok(
                json!({"contents":{"kind":"plaintext","value":format!("? value: {}\nerror: {}\nreturns from {}: {}", contract.value_type, contract.error_type, function, contract.return_type)},"range":indices[path.as_str()].range(contract.operator, self.encoding)}),
            );
        }
        let Some(target) = navigation::target_at(&project, path, byte) else {
            return Ok(if method == "textDocument/references" {
                json!([])
            } else {
                Value::Null
            });
        };
        let location = |path: &str, span| json!({"uri":self.uri(path),"range":indices[path].range(span, self.encoding)});
        match method {
            "textDocument/definition" => Ok(match &target {
                Target::Symbol { path, symbol, .. } if symbol.kind != SymbolKind::Builtin => {
                    location(path, symbol.declaration)
                }
                Target::Alias { import, .. } => location(&import.path, Span::new(0, 0)),
                _ => Value::Null,
            }),
            "textDocument/references" => {
                let include = params["context"]["includeDeclaration"]
                    .as_bool()
                    .ok_or_else(|| {
                        Fault::params("references context.includeDeclaration is required")
                    })?;
                Ok(Value::Array(
                    navigation::references(&project, &target, include)
                        .iter()
                        .map(|(p, s)| location(p, *s))
                        .collect(),
                ))
            }
            "textDocument/hover" => {
                let (text, occurrence) = match &target {
                    Target::Symbol {
                        symbol, occurrence, ..
                    } => {
                        let model = project.modules()[path.as_str()].semantic();
                        let captured = model.references.iter().any(|r| {
                            r.span == *occurrence
                                && r.symbol_id == symbol.id
                                && (r.role == "capture"
                                    || r.role == "capture_read"
                                    || (r.role == "indirect_call"
                                        && model.closures.iter().any(|c| {
                                            c.symbol_id == r.owner
                                                && c.captures
                                                    .iter()
                                                    .any(|v| v.symbol_id == symbol.id)
                                        })))
                        });
                        let text = if captured {
                            format!(
                                "captured {}: {}\ncopy_immutable; snapshot at creation, private values per invocation",
                                symbol.name,
                                symbol.ty.as_ref().expect("captured type")
                            )
                        } else {
                            describe(symbol)
                        };
                        (text, *occurrence)
                    }
                    Target::Alias {
                        import, occurrence, ..
                    } => (
                        format!("import {} -> {}", import.alias.text, import.path),
                        *occurrence,
                    ),
                };
                Ok(
                    json!({"contents":{"kind":"plaintext","value":text},"range":indices[path.as_str()].range(occurrence, self.encoding)}),
                )
            }
            "textDocument/prepareRename" | "textDocument/rename" => {
                let Target::Symbol {
                    symbol,
                    occurrence,
                    path: owner,
                } = target
                else {
                    return Err(Fault::failed("module alias rename is not implemented"));
                };
                if matches!(symbol.kind, SymbolKind::Builtin | SymbolKind::Closure) {
                    return Err(Fault::failed(
                        "builtin symbols and anonymous closure declarations cannot be renamed",
                    ));
                }
                if crate::stdlib::module(owner).is_some() {
                    return Err(Fault::failed(
                        "bundled standard-library symbols are read-only",
                    ));
                }
                if method.ends_with("prepareRename") {
                    return Ok(
                        json!({"range":indices[path.as_str()].range(occurrence, self.encoding),"placeholder":symbol.name}),
                    );
                }
                let preview = project::rename(
                    &project,
                    &ProjectRenameRequest {
                        schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                        expected_sources: project.sources(),
                        symbol_id: symbol.id.clone(),
                        new_name: field(params, "newName")?.into(),
                    },
                )
                .map_err(|e| {
                    Fault::failed(format!("{}: {}", e.diagnostic.code, e.diagnostic.message))
                })?;
                let mut edits: BTreeMap<String, Vec<Value>> = BTreeMap::new();
                for edit in preview.edits {
                    edits.entry(edit.path.clone()).or_default().push(json!({"range":indices[edit.path.as_str()].range(edit.span, self.encoding),"newText":edit.replacement}));
                }
                if self.document_changes {
                    Ok(
                        json!({"documentChanges":edits.into_iter().map(|(p, edits)| json!({"textDocument":{"uri":self.uri(&p),"version":self.document(&p).map(|d| d.version)},"edits":edits})).collect::<Vec<_>>()}),
                    )
                } else {
                    Ok(
                        json!({"changes":edits.into_iter().map(|(p, e)| (self.uri(&p), e)).collect::<BTreeMap<_, _>>()}),
                    )
                }
            }
            _ => unreachable!("validated feature"),
        }
    }
    fn symbols(&self, path: &str) -> Reply<Value> {
        let source = self.source(path)?;
        let index = LineIndex::new(&source);
        let location =
            |span| json!({"uri":self.uri(path),"range":index.range(span, self.encoding)});
        if let Ok(project) = self.compile()
            && let Some((_, module)) = project.modules().iter().find(|(p, _)| {
                p.as_str() == path || (cfg!(windows) && p.eq_ignore_ascii_case(path))
            })
        {
            return Ok(Value::Array(module.semantic().symbols.iter().filter(|s| s.kind != SymbolKind::Builtin).map(|s| json!({"name":s.name,"kind":symbol_kind(&s.kind),"location":location(s.declaration),"containerName":s.scope})).collect()));
        }
        let recovered = crate::parse_recovering(&source).map_err(|e| Fault::failed(e.message))?;
        let p = &recovered.program;
        let mut entries: Vec<_> = p
            .functions
            .iter()
            .map(|f| (&f.name, 12))
            .chain(p.records.iter().map(|r| (&r.name, 5)))
            .chain(p.enums.iter().map(|e| (&e.name, 10)))
            .collect();
        entries.sort_by_key(|(n, _)| n.span.start);
        Ok(Value::Array(
            entries
                .iter()
                .map(|(n, kind)| json!({"name":n.text,"kind":kind,"location":location(n.span)}))
                .collect(),
        ))
    }
}

#[derive(Deserialize)]
struct Change {
    range: Option<Range>,
    #[serde(rename = "rangeLength")]
    range_length: Option<u32>,
    text: String,
}
fn symbol_kind(kind: &SymbolKind) -> u8 {
    match kind {
        SymbolKind::Function | SymbolKind::Closure | SymbolKind::Builtin => 12,
        SymbolKind::Record => 5,
        SymbolKind::Enum => 10,
        SymbolKind::Opaque | SymbolKind::Resource => 5,
        SymbolKind::ResourceBinding => 13,
        SymbolKind::Variant => 14,
        SymbolKind::Field => 8,
        SymbolKind::TypeParameter => 26,
        _ => 13,
    }
}
fn describe(symbol: &Symbol) -> String {
    if symbol.kind == SymbolKind::Closure {
        return format!(
            "fn <closure>({}) -> {}\nexplicit immutable captures; anonymous declaration is read-only",
            symbol
                .parameters
                .as_ref()
                .expect("closure parameters")
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            symbol.ty.as_ref().expect("closure result")
        );
    }
    if let Some(contract) = &symbol.builtin {
        return format!(
            "builtin {}\n{}",
            symbol.name,
            serde_json::to_string_pretty(contract).expect("contract serialization")
        );
    }
    if symbol.kind == SymbolKind::Resource {
        return format!(
            "resource {}\nusing owns this handle; direct non-generic parameters borrow it without escape",
            symbol.name
        );
    }
    if symbol.kind == SymbolKind::ResourceBinding {
        return format!(
            "borrowed {}: {}\nclosed on every exit from its using block",
            symbol.name,
            symbol.ty.as_ref().expect("resource type")
        );
    }
    if symbol.kind == SymbolKind::Opaque {
        return format!(
            "opaque {}\nrepresentation and construction are not exposed in source",
            symbol.name
        );
    }
    let ty = symbol
        .ty
        .as_ref()
        .map_or_else(|| "?".into(), ToString::to_string);
    if let Some(parameters) = &symbol.parameters {
        format!(
            "fn {}{}({}) -> {ty}{}",
            symbol.name,
            if symbol.type_parameters.is_empty() {
                String::new()
            } else {
                format!(
                    "<{}>",
                    symbol
                        .type_parameters
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            },
            parameters
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            if symbol.resource_finalizer {
                "\nowner only: finalization must use its direct using binding"
            } else if symbol.entry_only {
                "\nentry only: acquire authority here and pass it to functions"
            } else {
                ""
            }
        )
    } else {
        format!(
            "{}: {ty}{}",
            symbol.name,
            if symbol.mutable { " (mutable)" } else { "" }
        )
    }
}

pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<u8> {
    let mut session = Session::default();
    while let Some(body) = transport::read_frame(&mut input)? {
        let messages = match serde_json::from_slice::<Value>(&body) {
            Ok(message) => session.handle(message),
            Err(_) => vec![response(
                Value::Null,
                Err(Fault {
                    code: -32700,
                    message: "invalid JSON content".into(),
                }),
            )],
        };
        for message in messages {
            transport::write_frame(&mut output, &message)?;
        }
        if let Some(code) = session.exit_code() {
            return Ok(code);
        }
    }
    Ok(if session.shutdown { 0 } else { 1 })
}

#[cfg(test)]
mod locator_tests {
    use super::*;
    #[test]
    fn locator_overflow_stops_session_without_losing_prior_ownership() {
        let root = std::fs::canonicalize(std::env::current_dir().unwrap()).unwrap();
        let locator = uri::from_path(&root.join("main.origin")).unwrap();
        let mut session = Session {
            root: Some(root),
            ..Session::default()
        };
        let mut remaining =
            crate::analysis::DOCUMENT_LOCATOR_BYTES - locator.len() - "main.origin".len() + 1;
        for i in 0..16 {
            let path = format!("owned{i}.origin");
            let size = remaining.min(262_144);
            session.documents.insert(
                path.clone(),
                Document {
                    uri: "a".repeat(size - path.len()),
                    text: "owned".into(),
                    version: 7,
                    synchronized: true,
                },
            );
            remaining -= size;
        }
        assert_eq!(remaining, 0);
        let error = session
            .open(&json!({"textDocument":{"uri":locator,"version":1,"text":"print(1);"}}))
            .unwrap_err();
        assert!(error.message.contains("locator budget"));
        assert_eq!(session.exit_code(), Some(1));
        assert!(!session.documents.contains_key("main.origin"));
        assert_eq!(session.documents.len(), 16);
        assert!(
            session
                .documents
                .values()
                .all(|d| d.synchronized && d.text == "owned" && d.version == 7)
        );
    }
}
