//! Immutable, source-attributed module snapshots. File IO is confined to `load`;
//! compilation, execution and edit previews also work with in-memory sources.
use crate::{
    SyntaxSnapshot,
    builtins::Intrinsic,
    diagnostic::{Diagnostic, Span},
    edit::{OffsetMap, assemble},
    protocol, runtime,
    semantic::{self, SemanticModel, SymbolKind},
    syntax::*,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "native-host")]
use std::{fs, path::Path};

const MODULE_LIMIT: usize = 64;
const PROJECT_BYTES: usize = 4 * 1_048_576;
const IMPORT_DEPTH: usize = 32;

#[derive(Debug, Clone, Serialize)]
pub struct ProjectDiagnostic {
    pub path: String,
    pub source: String,
    pub diagnostic: Box<Diagnostic>,
}
fn error(
    path: &str,
    source: &str,
    code: &str,
    message: impl Into<String>,
    span: Span,
) -> ProjectDiagnostic {
    ProjectDiagnostic {
        path: crate::analysis::label(path),
        source: crate::analysis::source_prefix(source).into(),
        diagnostic: Box::new(Diagnostic::new(code, message, span)),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ResolvedImport {
    pub alias: Name,
    pub path: String,
    pub span: Span,
}
#[derive(Debug, Clone, Serialize)]
pub struct ModuleReference {
    pub alias: String,
    pub target: String,
    pub span: Span,
}
#[derive(Debug)]
pub struct ModuleCompilation {
    syntax: SyntaxSnapshot,
    semantic: SemanticModel,
    imports: Vec<ResolvedImport>,
    module_references: Vec<ModuleReference>,
}
impl ModuleCompilation {
    pub fn syntax(&self) -> &SyntaxSnapshot {
        &self.syntax
    }
    pub fn semantic(&self) -> &SemanticModel {
        &self.semantic
    }
    pub fn imports(&self) -> &[ResolvedImport] {
        &self.imports
    }
    pub fn module_references(&self) -> &[ModuleReference] {
        &self.module_references
    }
}

#[derive(Debug)]
pub struct ProjectCompilation {
    analysis_budget: crate::analysis::Report,
    entry: String,
    modules: BTreeMap<String, ModuleCompilation>,
    // Private lowering qualifies callees and relocates ranges; source ASTs stay intact.
    linked: Program,
    offsets: BTreeMap<String, usize>,
}
impl ProjectCompilation {
    pub fn lower_ir(&self) -> Result<crate::ir::CheckedIr, crate::ir::Error> {
        self.lower_ir_with_limits(crate::ir::Limits::default())
    }
    pub fn lower_ir_with_limits(
        &self,
        limits: crate::ir::Limits,
    ) -> Result<crate::ir::CheckedIr, crate::ir::Error> {
        crate::ir::project(self, limits)
    }
    pub fn analysis_budget(&self) -> crate::analysis::Report {
        self.analysis_budget
    }
    pub fn entry(&self) -> &str {
        &self.entry
    }
    pub fn modules(&self) -> &BTreeMap<String, ModuleCompilation> {
        &self.modules
    }
    pub fn sources(&self) -> BTreeMap<String, String> {
        self.modules
            .iter()
            .map(|(p, m)| (p.clone(), m.syntax.source.clone()))
            .collect()
    }
    pub fn effects(&self) -> crate::effects::EffectReport {
        crate::effects::project(self)
    }
    pub fn inspect(&self) -> serde_json::Value {
        let modules: Vec<_> = self.modules.iter().map(|(path,m)| serde_json::json!({
            "id":format!("{path}#module"), "path":path, "source":m.syntax.source,
            "source_kind":if crate::stdlib::module(path).is_some() {"bundled_standard_library"} else {"file"},
            "read_only":crate::stdlib::module(path).is_some(),
            "imports":m.imports, "module_references":m.module_references, "semantic":m.semantic
        })).collect();
        let imports: Vec<_> = self.modules.iter().flat_map(|(p,m)| m.imports.iter().map(move |i|
            serde_json::json!({"from":format!("{p}#module"), "to":format!("{}#module",i.path), "kind":"import"})
        )).collect();
        serde_json::json!({"schema_version":protocol::PROJECT_SCHEMA,"entry":self.entry,"modules":modules,"dependencies":imports,"analysis_budget":self.analysis_budget})
    }
    pub fn run(&self) -> Result<Vec<String>, ProjectDiagnostic> {
        self.run_with_io(&mut crate::host_io::IoHost::default())
    }
    pub fn run_with_io(
        &self,
        host: &mut crate::host_io::IoHost,
    ) -> Result<Vec<String>, ProjectDiagnostic> {
        self.run_measured_with_io(host).result
    }
    pub fn run_measured(&self) -> crate::execution::MeasuredRun<ProjectDiagnostic> {
        self.run_measured_with_io(&mut crate::host_io::IoHost::default())
    }
    pub fn run_measured_with_io(
        &self,
        host: &mut crate::host_io::IoHost,
    ) -> crate::execution::MeasuredRun<ProjectDiagnostic> {
        let measured = runtime::execute_measured(&self.linked, host);
        crate::execution::MeasuredRun {
            result: measured.result.map_err(|mut diagnostic| {
                let (path, base) = self
                    .offsets
                    .iter()
                    .find(|(p, b)| {
                        diagnostic.span.start >= **b
                            && diagnostic.span.start <= **b + self.modules[*p].syntax.source.len()
                    })
                    .expect("linked runtime ranges belong to a module");
                diagnostic.span.start -= base;
                diagnostic.span.end -= base;
                ProjectDiagnostic {
                    path: path.clone(),
                    source: self.modules[path].syntax.source.clone(),
                    diagnostic: Box::new(diagnostic),
                }
            }),
            metrics: measured.metrics,
        }
    }
}

// Paths are portable, relative ASCII .origin paths. Imports may use .. while
// remaining inside the explicit root; snapshots themselves use normalized paths.
fn resolve(from: &str, input: &str) -> Result<String, &'static str> {
    if input.len() > crate::analysis::MODULE_PATH_BYTES
        || from.len() > crate::analysis::MODULE_PATH_BYTES
    {
        return Err("module path exceeds limit (1024 bytes)");
    }
    if crate::stdlib::module(input).is_some() {
        return Ok(input.into());
    }
    if input.is_empty() || input.starts_with('/') || input.contains('\\') || input.contains(':') {
        return Err("module paths must be relative and use forward slashes");
    }
    let mut parts: Vec<_> = from
        .rsplit_once('/')
        .map_or(Vec::new(), |(p, _)| p.split('/').collect());
    for part in input.split('/') {
        match part {
            "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err("module path escapes the project root");
                }
            }
            "" => return Err("empty module path component"),
            _ if crate::analysis::component(part) => parts.push(part),
            _ => return Err("module path component is not portable or exceeds 255 bytes"),
        }
    }
    let path = parts.join("/");
    crate::analysis::module_path(&path)?;
    Ok(path)
}

struct ParsedModule {
    syntax: SyntaxSnapshot,
    imports: Vec<ResolvedImport>,
}
struct Loader<F> {
    reader: F,
    modules: BTreeMap<String, ParsedModule>,
    folded_paths: BTreeSet<String>,
    bytes: usize,
    tokens: usize,
}
impl<F: FnMut(&str) -> Result<String, String>> Loader<F> {
    fn visit(
        &mut self,
        path: &str,
        depth: usize,
        site: Option<(&str, Span)>,
    ) -> Result<(), ProjectDiagnostic> {
        if self.modules.contains_key(path) {
            return Ok(());
        } // cycles need no initialization order
        let fail = |code, message: String| {
            let (owner, span) = site.unwrap_or((path, Span::new(0, 0)));
            let source = self
                .modules
                .get(owner)
                .map_or("", |m| m.syntax.source.as_str());
            error(owner, source, code, message, span)
        };
        if depth > IMPORT_DEPTH {
            return Err(fail(
                "E0507",
                "import depth exceeds prototype limit (32)".into(),
            ));
        }
        if self.modules.len() >= MODULE_LIMIT {
            return Err(fail(
                "E0507",
                "project exceeds prototype module limit (64)".into(),
            ));
        }
        if self.folded_paths.contains(&path.to_ascii_lowercase()) {
            return Err(fail(
                "E0501",
                format!("module paths differ only in letter case: {path}"),
            ));
        }
        let source = if let Some(module) = crate::stdlib::module(path) {
            Ok(module.source.into())
        } else {
            (self.reader)(path)
        }
        .map_err(|m| {
            fail(
                if site.is_some() { "E0503" } else { "E0900" },
                format!("cannot load module '{path}': {m}"),
            )
        })?;
        if self.bytes.saturating_add(source.len()) > PROJECT_BYTES {
            return Err(fail(
                "E0507",
                "project sources exceed prototype limit (4 MiB)".into(),
            ));
        }
        let syntax = crate::parse_limited(&source, crate::analysis::TOKEN_LIMIT - self.tokens)
            .map_err(|diagnostic| ProjectDiagnostic {
                path: path.into(),
                source: source.clone(),
                diagnostic: Box::new(diagnostic),
            })?;
        self.tokens += syntax.tokens.len();
        let mut aliases = BTreeSet::new();
        let mut imports = Vec::new();
        for import in &syntax.program.imports {
            if Intrinsic::from_name(&import.alias.text).is_some()
                || !aliases.insert(import.alias.text.clone())
            {
                return Err(error(
                    path,
                    &source,
                    "E0504",
                    format!("duplicate or reserved module alias '{}'", import.alias.text),
                    import.alias.span,
                ));
            }
            let target = resolve(path, &import.path)
                .map_err(|m| error(path, &source, "E0501", m, import.path_span))?;
            imports.push(ResolvedImport {
                alias: import.alias.clone(),
                path: target,
                span: import.span,
            });
        }
        self.bytes += source.len();
        self.folded_paths.insert(path.to_ascii_lowercase());
        self.modules.insert(
            path.into(),
            ParsedModule {
                syntax,
                imports: imports.clone(),
            },
        );
        for import in imports {
            self.visit(&import.path, depth + 1, Some((path, import.span)))?;
        }
        Ok(())
    }
}

fn validate_stdlib_source(
    entry: &str,
    sources: &BTreeMap<String, String>,
) -> Result<(), ProjectDiagnostic> {
    if sources.iter().any(|(path, source)| {
        crate::stdlib::MODULES
            .iter()
            .any(|m| path.eq_ignore_ascii_case(m.key) && (path != m.key || source != m.source))
    }) {
        return Err(error(
            entry,
            sources.get(entry).map_or("", String::as_str),
            "E0508",
            "bundled standard-library source cannot be overridden",
            Span::new(0, 0),
        ));
    }
    Ok(())
}

pub fn compile_project(
    entry: &str,
    sources: &BTreeMap<String, String>,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    compile_project_with_limits(entry, sources, crate::analysis::Limits::default())
}
pub fn compile_project_with_limits(
    entry: &str,
    sources: &BTreeMap<String, String>,
    limits: crate::analysis::Limits,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    validate_stdlib_source(entry, sources)?;
    build(entry, limits, |path| {
        let source = sources
            .get(path)
            .ok_or_else(|| "source is absent from the snapshot".to_owned())?;
        if source.len() > 1_048_576 {
            return Err("source exceeds prototype limit (1 MiB)".into());
        }
        Ok(source.clone())
    })
}

/// The entry's canonical parent is the root. Canonical targets must stay inside
/// it, including when a path crosses a symlink/junction. This is not a sandbox.
#[cfg(feature = "native-host")]
pub fn load(entry: impl AsRef<Path>) -> Result<ProjectCompilation, ProjectDiagnostic> {
    load_with_limits(entry, crate::analysis::Limits::default())
}
#[cfg(feature = "native-host")]
pub fn load_with_limits(
    entry: impl AsRef<Path>,
    limits: crate::analysis::Limits,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    let requested = entry.as_ref();
    let absolute = fs::canonicalize(requested).map_err(|e| {
        error(
            &requested.display().to_string(),
            "",
            "E0900",
            format!("cannot read entry module: {e}"),
            Span::new(0, 0),
        )
    })?;
    let root = absolute.parent().expect("canonical file parent");
    let name = absolute
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            error(
                "",
                "",
                "E0501",
                "entry filename is not valid UTF-8",
                Span::new(0, 0),
            )
        })?;
    load_with_overlays_and_limits(root, name, &BTreeMap::new(), limits)
}

/// Read reachable modules beneath an explicit root, with editor-owned text
/// taking precedence over disk. The ordinary graph/source limits still apply.
/// Canonical checks restrict reads; they are not race-free filesystem isolation.
#[cfg(feature = "native-host")]
pub fn load_with_overlays(
    root: impl AsRef<Path>,
    entry: &str,
    overlays: &BTreeMap<String, String>,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    load_with_overlays_and_limits(root, entry, overlays, crate::analysis::Limits::default())
}
#[cfg(feature = "native-host")]
pub fn load_with_overlays_and_limits(
    root: impl AsRef<Path>,
    entry: &str,
    overlays: &BTreeMap<String, String>,
    limits: crate::analysis::Limits,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    validate_stdlib_source(entry, overlays)?;
    let root = fs::canonicalize(root).map_err(|e| {
        error(
            entry,
            "",
            "E0900",
            format!("cannot read project root: {e}"),
            Span::new(0, 0),
        )
    })?;
    let mut reader = crate::transaction::SourceRead::new(&root)?;
    let result = build(entry, limits, |path| {
        if let Some(source) = overlays.get(path).or_else(|| {
            cfg!(windows)
                .then(|| {
                    overlays
                        .iter()
                        .find(|(p, _)| p.eq_ignore_ascii_case(path))
                        .map(|(_, s)| s)
                })
                .flatten()
        }) {
            if source.len() > 1_048_576 {
                return Err("source exceeds prototype limit (1 MiB)".into());
            }
            // New unsaved files need not exist; their nearest existing ancestor
            // must still stay under the canonical root.
            let mut candidate = root.join(path);
            while !candidate.exists() {
                if !candidate.pop() {
                    return Err("cannot resolve overlay parent".into());
                }
            }
            let target = fs::canonicalize(candidate).map_err(|e| e.to_string())?;
            if !target.starts_with(&root) {
                return Err("canonical overlay target escapes the project root".into());
            }
            reader
                .watch(if target.is_dir() {
                    &target
                } else {
                    target.parent().expect("source parent")
                })
                .map_err(|e| e.diagnostic.message)?;
            return Ok(source.clone());
        }
        let target = fs::canonicalize(root.join(path)).map_err(|e| e.to_string())?;
        if !target.starts_with(&root) {
            return Err("canonical target escapes the project root".into());
        }
        reader.read(&target)
    });
    reader.check()?;
    result
}

fn qualify(path: &str, id: &str) -> String {
    if id == "prelude" || id.starts_with("builtin:") || id.contains('#') {
        id.into()
    } else {
        format!("{path}#{id}")
    }
}
#[cfg(feature = "native-host")]
pub(crate) fn compile_reader(
    entry: &str,
    reader: impl FnMut(&str) -> Result<String, String>,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    build(entry, crate::analysis::Limits::default(), reader)
}
fn build(
    entry: &str,
    limits: crate::analysis::Limits,
    reader: impl FnMut(&str) -> Result<String, String>,
) -> Result<ProjectCompilation, ProjectDiagnostic> {
    if let Some(module) = crate::stdlib::module(entry) {
        return Err(error(
            entry,
            module.source,
            "E0501",
            "bundled standard modules cannot be project entries",
            Span::new(0, 0),
        ));
    }
    let normalized =
        resolve("", entry).map_err(|m| error(entry, "", "E0501", m, Span::new(0, 0)))?;
    if normalized != entry {
        return Err(error(
            entry,
            "",
            "E0501",
            "snapshot entry path must be normalized",
            Span::new(0, 0),
        ));
    }
    let mut loader = Loader {
        reader,
        modules: BTreeMap::new(),
        folded_paths: BTreeSet::new(),
        bytes: 0,
        tokens: 0,
    };
    loader.visit(entry, 0, None)?;
    let programs = loader
        .modules
        .iter()
        .map(|(path, module)| (path.clone(), &module.syntax.program))
        .collect();
    let budget = crate::analysis::prepare(&programs, limits).map_err(|e| ProjectDiagnostic {
        source: loader.modules[&e.path].syntax.source.clone(),
        path: e.path,
        diagnostic: Box::new(e.diagnostic),
    })?;
    let import_paths = loader
        .modules
        .iter()
        .map(|(path, module)| {
            (
                path.clone(),
                module
                    .imports
                    .iter()
                    .map(|i| (i.alias.text.clone(), i.path.clone()))
                    .collect(),
            )
        })
        .collect();
    let interfaces =
        crate::types::build(&programs, &import_paths).map_err(|e| ProjectDiagnostic {
            source: loader.modules[&e.path].syntax.source.clone(),
            path: e.path,
            diagnostic: Box::new(e.diagnostic),
        })?;
    let mut modules = BTreeMap::new();
    let catalog = crate::generics::Catalog::new(
        interfaces
            .modules
            .values()
            .flat_map(|m| m.values())
            .cloned(),
    );
    for (path, parsed) in &loader.modules {
        if path != entry
            && let Some(statement) = parsed.syntax.program.statements.first()
        {
            return Err(error(
                path,
                &parsed.syntax.source,
                "E0505",
                "imported modules may contain imports, records, enums and functions, but no script statements",
                statement.span,
            ));
        }
        let imports = parsed
            .imports
            .iter()
            .map(|import| (import.alias.text.clone(), &interfaces.modules[&import.path]))
            .collect();
        let mut model = semantic::analyze_module(
            &parsed.syntax.program,
            path,
            &interfaces.modules[path],
            &imports,
            &interfaces.records,
            &interfaces.enums,
            semantic::AnalysisContext {
                catalog: &catalog,
                budget: &budget,
            },
        )
        .map_err(|diagnostic| ProjectDiagnostic {
            path: path.clone(),
            source: parsed.syntax.source.clone(),
            diagnostic: Box::new(diagnostic),
        })?;
        model.schema_version = protocol::PROJECT_SEMANTIC_SCHEMA.into();
        for scope in &mut model.scopes {
            scope.id = qualify(path, &scope.id);
            scope.parent = scope.parent.as_ref().map(|id| qualify(path, id));
            scope.owner = qualify(path, &scope.owner);
        }
        for symbol in &mut model.symbols {
            symbol.id = qualify(path, &symbol.id);
            symbol.scope = qualify(path, &symbol.scope);
        }
        for resource in &mut model.resource_scopes {
            resource.owner = qualify(path, &resource.owner);
            resource.binding = qualify(path, &resource.binding);
            resource.error_binding = resource.error_binding.as_ref().map(|id| qualify(path, id));
        }
        for closure in &mut model.closures {
            closure.symbol_id = qualify(path, &closure.symbol_id);
            closure.creator = qualify(path, &closure.creator);
            for capture in &mut closure.captures {
                capture.symbol_id = qualify(path, &capture.symbol_id);
            }
        }
        for reference in &mut model.references {
            reference.symbol_id = qualify(path, &reference.symbol_id);
            reference.owner = qualify(path, &reference.owner);
            reference.scope = qualify(path, &reference.scope);
        }
        for dependency in &mut model.dependencies {
            dependency.from = qualify(path, &dependency.from);
            dependency.to = qualify(path, &dependency.to);
        }
        model.scopes.sort_by_key(|s| (s.span.start, s.id.clone()));
        model
            .symbols
            .sort_by_key(|s| (s.declaration.start, s.id.clone()));
        model.dependencies.sort();
        modules.insert(path.clone(), model);
    }
    let mut linked = Program {
        span: Span::new(0, 0),
        imports: Vec::new(),
        functions: Vec::new(),
        records: Vec::new(),
        enums: Vec::new(),
        opaques: Vec::new(),
        resources: Vec::new(),
        statements: Vec::new(),
    };
    let mut offsets = BTreeMap::new();
    let mut base = 0;
    let mut result = BTreeMap::new();
    for (path, parsed) in loader.modules {
        offsets.insert(path.clone(), base);
        let mut lower = Lowering {
            indirect: modules[&path]
                .references
                .iter()
                .filter(|r| r.role == "indirect_call")
                .map(|r| r.span.start)
                .collect(),
            path: &path,
            base,
            imports: &parsed.imports,
            references: Vec::new(),
        };
        for opaque in &parsed.syntax.program.opaques {
            let mut opaque = opaque.clone();
            opaque.name.text = format!("{path}#{}", opaque.name.text);
            lower.span(&mut opaque.name.span);
            lower.span(&mut opaque.span);
            linked.opaques.push(opaque);
        }
        for opaque in &parsed.syntax.program.resources {
            let mut opaque = opaque.clone();
            opaque.name.text = format!("{path}#{}", opaque.name.text);
            lower.span(&mut opaque.name.span);
            lower.span(&mut opaque.span);
            linked.resources.push(opaque);
        }
        for record in &parsed.syntax.program.records {
            let mut record = record.clone();
            record.name.text = format!("{path}#{}", record.name.text);
            lower.span(&mut record.name.span);
            lower.span(&mut record.span);
            for parameter in &mut record.type_parameters {
                lower.span(&mut parameter.span);
            }
            for field in &mut record.fields {
                lower.span(&mut field.name.span);
                lower.ty(&mut field.ty);
            }
            linked.records.push(record);
        }
        for item in &parsed.syntax.program.enums {
            let mut item = item.clone();
            item.name.text = format!("{path}#{}", item.name.text);
            lower.span(&mut item.name.span);
            lower.span(&mut item.span);
            for parameter in &mut item.type_parameters {
                lower.span(&mut parameter.span);
            }
            for variant in &mut item.variants {
                lower.span(&mut variant.name.span);
                lower.span(&mut variant.span);
                for field in &mut variant.fields {
                    lower.span(&mut field.name.span);
                    lower.ty(&mut field.ty);
                }
            }
            linked.enums.push(item);
        }
        for function in &parsed.syntax.program.functions {
            let mut function = function.clone();
            function.name.text = format!("{path}#{}", function.name.text);
            lower.span(&mut function.name.span);
            lower.span(&mut function.span);
            for parameter in &mut function.type_parameters {
                lower.span(&mut parameter.span);
            }
            for parameter in &mut function.params {
                lower.span(&mut parameter.name.span);
                lower.ty(&mut parameter.ty);
            }
            lower.ty(&mut function.result);
            lower.block(&mut function.body);
            linked.functions.push(function);
        }
        if path == entry {
            linked.span = parsed.syntax.program.span;
            lower.span(&mut linked.span);
            linked.statements = parsed.syntax.program.statements.clone();
            for statement in &mut linked.statements {
                lower.statement(statement);
            }
        }
        lower.references.sort_by_key(|r| r.span.start);
        let references = lower.references;
        base += parsed.syntax.source.len() + 1;
        result.insert(
            path.clone(),
            ModuleCompilation {
                syntax: parsed.syntax,
                semantic: modules.remove(&path).expect("checked module"),
                imports: parsed.imports,
                module_references: references,
            },
        );
    }
    Ok(ProjectCompilation {
        analysis_budget: budget.report(),
        entry: entry.into(),
        modules: result,
        linked,
        offsets,
    })
}

struct Lowering<'a> {
    indirect: BTreeSet<usize>,
    path: &'a str,
    base: usize,
    imports: &'a [ResolvedImport],
    references: Vec<ModuleReference>,
}
impl Lowering<'_> {
    fn ty(&mut self, ty: &mut Type) {
        match ty {
            Type::Function { parameters, result } => {
                for parameter in parameters {
                    self.ty(parameter);
                }
                self.ty(result);
            }
            Type::List(t) => self.ty(t),
            Type::Named {
                name,
                qualifier,
                arguments,
            } => {
                for argument in arguments {
                    self.ty(argument);
                }
                if let Some(q) = qualifier {
                    let import = self
                        .imports
                        .iter()
                        .find(|i| i.alias.text == q.text)
                        .expect("checked type qualifier");
                    self.references.push(ModuleReference {
                        alias: q.text.clone(),
                        target: format!("{}#module", import.path),
                        span: q.span,
                    });
                    self.span(&mut q.span);
                }
                self.span(&mut name.span);
            }
            _ => {}
        }
    }
    fn callee(&mut self, callee: &mut Name, qualifier: &mut Option<Name>, constructor: bool) {
        if qualifier.is_none() && self.indirect.contains(&callee.span.start) {
            self.span(&mut callee.span);
            return;
        }
        let qualified = qualifier.is_some();
        let target = if let Some(q) = qualifier.take() {
            let import = self
                .imports
                .iter()
                .find(|i| i.alias.text == q.text)
                .expect("checked qualifier");
            self.references.push(ModuleReference {
                alias: q.text,
                target: format!("{}#module", import.path),
                span: q.span,
            });
            &import.path
        } else {
            self.path
        };
        if constructor || qualified || Intrinsic::from_name(&callee.text).is_none() {
            callee.text = format!("{target}#{}", callee.text);
        }
        self.span(&mut callee.span);
    }
    fn span(&self, span: &mut Span) {
        span.start += self.base;
        span.end += self.base;
    }
    fn block(&mut self, block: &mut Block) {
        self.span(&mut block.span);
        for s in &mut block.statements {
            self.statement(s);
        }
    }
    fn statement(&mut self, statement: &mut Stmt) {
        self.span(&mut statement.span);
        match &mut statement.kind {
            StmtKind::Binding {
                name,
                value,
                annotation,
                ..
            } => {
                self.span(&mut name.span);
                if let Some(ty) = annotation {
                    self.ty(ty);
                }
                self.expression(value);
            }
            StmtKind::Assign { name, path, value } => {
                self.span(&mut name.span);
                for projection in path {
                    match projection {
                        Projection::Index { index } => self.expression(index),
                        Projection::Field { name } => self.span(&mut name.span),
                    }
                }
                self.expression(value);
            }
            StmtKind::Using { data } => {
                let Using {
                    name,
                    value,
                    body,
                    error,
                    else_body,
                } = data.as_mut();
                self.span(&mut name.span);
                self.expression(value);
                self.block(body);
                self.span(&mut error.span);
                self.block(else_body);
            }
            StmtKind::Block { body } => self.block(body),
            StmtKind::Match { value, arms } => {
                self.expression(value);
                for arm in arms {
                    self.span(&mut arm.span);
                    self.callee(&mut arm.pattern.enum_name, &mut arm.pattern.qualifier, true);
                    self.span(&mut arm.pattern.variant.span);
                    for field in &mut arm.pattern.fields {
                        self.span(&mut field.name.span);
                        self.span(&mut field.binding.span);
                    }
                    self.block(&mut arm.body);
                }
            }
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                self.expression(condition);
                self.block(then_branch);
                if let Some(s) = else_branch {
                    self.statement(s);
                }
            }
            StmtKind::While { condition, body } => {
                self.expression(condition);
                self.block(body);
            }
            StmtKind::For {
                name,
                collection,
                body,
            } => {
                self.span(&mut name.span);
                self.expression(collection);
                self.block(body);
            }
            StmtKind::Return { value: Some(value) } | StmtKind::Expression { value } => {
                self.expression(value)
            }
            StmtKind::Break | StmtKind::Continue | StmtKind::Return { value: None } => {}
        }
    }
    fn expression(&mut self, expression: &mut Expr) {
        self.span(&mut expression.span);
        match &mut expression.kind {
            ExprKind::Closure { data } => {
                self.span(&mut data.keyword);
                for capture in &mut data.captures {
                    self.span(&mut capture.span);
                }
                for parameter in &mut data.params {
                    self.span(&mut parameter.name.span);
                    self.ty(&mut parameter.ty);
                }
                self.ty(&mut data.result);
                self.block(&mut data.body);
            }
            ExprKind::FunctionReference {
                callee,
                qualifier,
                type_arguments,
            } => {
                for argument in type_arguments {
                    self.ty(argument);
                }
                self.callee(callee, qualifier, false);
            }
            ExprKind::Name { name } => self.span(&mut name.span),
            ExprKind::Propagate { operand, operator } => {
                self.span(operator);
                self.expression(operand);
            }
            ExprKind::Unary { operand, .. } => self.expression(operand),
            ExprKind::Binary { left, right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            ExprKind::List { elements } => {
                for element in elements {
                    self.expression(element);
                }
            }
            ExprKind::Index { collection, index } => {
                self.expression(collection);
                self.expression(index);
            }
            ExprKind::Field { record, name } => {
                self.expression(record);
                self.span(&mut name.span);
            }
            ExprKind::Construct {
                callee,
                qualifier,
                fields,
                type_arguments,
            } => {
                for argument in type_arguments {
                    self.ty(argument);
                }
                self.callee(callee, qualifier, true);
                for field in fields {
                    self.span(&mut field.name.span);
                    self.expression(&mut field.value);
                }
            }
            ExprKind::Variant {
                enum_name,
                qualifier,
                variant,
                fields,
                type_arguments,
            } => {
                for argument in type_arguments {
                    self.ty(argument);
                }
                self.callee(enum_name, qualifier, true);
                self.span(&mut variant.span);
                for field in fields {
                    self.span(&mut field.name.span);
                    self.expression(&mut field.value);
                }
            }
            ExprKind::Call {
                callee,
                qualifier,
                arguments,
                type_arguments,
            } => {
                for argument in type_arguments {
                    self.ty(argument);
                }
                self.callee(callee, qualifier, false);
                for argument in arguments {
                    self.expression(argument);
                }
            }
            ExprKind::Int { .. } | ExprKind::Bool { .. } | ExprKind::Text { .. } => {}
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRenameRequest {
    pub schema_version: String,
    pub expected_sources: BTreeMap<String, String>,
    pub symbol_id: String,
    pub new_name: String,
}
#[derive(Debug, Serialize)]
pub struct ProjectTextEdit {
    pub path: String,
    pub span: Span,
    pub replacement: String,
}
#[derive(Debug, Serialize)]
pub struct ProjectRenamePreview {
    pub schema_version: String,
    pub symbol_id: String,
    pub base_sources: BTreeMap<String, String>,
    pub new_sources: BTreeMap<String, String>,
    pub edits: Vec<ProjectTextEdit>,
    pub validation: String,
}

/// Recheck every reachable module and preserve mapped declarations/references.
/// No disk writes, partial apply, or behavior-equivalence claim.
pub fn rename(
    project: &ProjectCompilation,
    request: &ProjectRenameRequest,
) -> Result<ProjectRenamePreview, ProjectDiagnostic> {
    let fail = |code, message| {
        error(
            &project.entry,
            &project.modules[&project.entry].syntax.source,
            code,
            message,
            Span::new(0, 0),
        )
    };
    if request.schema_version != protocol::PROJECT_RENAME_SCHEMA {
        return Err(fail("E0400", "unsupported project rename schema"));
    }
    let base_sources = project.sources();
    if request.expected_sources != base_sources {
        return Err(fail(
            "E0401",
            "stale project snapshot; all reachable sources must match exactly",
        ));
    }
    if !crate::lexer::is_identifier(&request.new_name) {
        return Err(fail(
            "E0404",
            "new name must be a non-keyword ASCII identifier of at most 256 bytes",
        ));
    }
    if request.symbol_id.starts_with("builtin:") {
        return Err(fail("E0403", "builtin symbols cannot be renamed"));
    }
    let (definition, symbol) = project
        .modules
        .iter()
        .find_map(|(p, m)| {
            m.semantic
                .symbols
                .iter()
                .find(|s| s.id == request.symbol_id)
                .map(|s| (p, s))
        })
        .ok_or_else(|| fail("E0402", "symbol ID does not exist in this project snapshot"))?;
    if crate::stdlib::module(definition).is_some() {
        return Err(fail(
            "E0403",
            "bundled standard-library symbols are read-only",
        ));
    }
    if symbol.kind == SymbolKind::Closure {
        return Err(fail(
            "E0403",
            "anonymous closure declarations cannot be renamed",
        ));
    }
    let mut sites = vec![(definition.clone(), symbol.declaration)];
    for (path, module) in &project.modules {
        for reference in &module.semantic.references {
            if reference.symbol_id == symbol.id {
                sites.push((path.clone(), reference.span));
            }
        }
    }
    sites.sort_by_key(|(path, span)| (path.clone(), span.start));
    let mut mappings = BTreeMap::new();
    let mut sizes = BTreeMap::new();
    let mut total = 0usize;
    for (path, source) in &base_sources {
        let mapping = OffsetMap::new(
            sites
                .iter()
                .filter(|(p, _)| p == path)
                .map(|(_, span)| (*span, request.new_name.len())),
        )
        .ok_or_else(|| fail("E0405", "rename output size overflow"))?;
        let size = mapping
            .offset(source.len())
            .filter(|len| *len <= 1_048_576)
            .ok_or_else(|| {
                fail(
                    "E0405",
                    "rename would exceed prototype source limit (1 MiB)",
                )
            })?;
        total = total
            .checked_add(size)
            .filter(|len| *len <= PROJECT_BYTES)
            .ok_or_else(|| {
                fail(
                    "E0405",
                    "rename would exceed prototype project limit (4 MiB)",
                )
            })?;
        sizes.insert(path.clone(), size);
        mappings.insert(path.clone(), mapping);
    }
    let new_sources: BTreeMap<_, _> = base_sources
        .iter()
        .map(|(path, source)| {
            (
                path.clone(),
                assemble(
                    source,
                    sites
                        .iter()
                        .filter(|(p, _)| p == path)
                        .map(|(_, span)| (*span, request.new_name.as_str())),
                    sizes[path],
                ),
            )
        })
        .collect();
    let updated = compile_project_with_limits(
        &project.entry,
        &new_sources,
        project.analysis_budget().limits,
    )
    .map_err(|e| {
        error(
            &e.path,
            &e.source,
            "E0405",
            format!(
                "project rename rejected by compiler: {}",
                e.diagnostic.message
            ),
            e.diagnostic.span,
        )
    })?;
    let offset = |path: &str, old| {
        mappings[path]
            .offset(old)
            .expect("preflight checked edit offset")
    };
    let mut ids: BTreeMap<_, _> = Intrinsic::ALL
        .iter()
        .map(|i| {
            let id = format!("builtin:{}", i.name());
            (id.clone(), id)
        })
        .collect();
    for (path, module) in &project.modules {
        let new = &updated.modules[path].semantic;
        let declarations: BTreeMap<_, _> = new
            .symbols
            .iter()
            .map(|s| (s.declaration.start, s))
            .collect();
        if module.semantic.symbols.len() != new.symbols.len() {
            return Err(fail("E0406", "rename changed declaration structure"));
        }
        for old in module
            .semantic
            .symbols
            .iter()
            .filter(|s| s.kind != SymbolKind::Builtin)
        {
            let Some(found) = declarations.get(&offset(path, old.declaration.start)) else {
                return Err(fail("E0406", "rename changed declaration structure"));
            };
            if found.kind != old.kind || found.mutable != old.mutable {
                return Err(fail(
                    "E0406",
                    "rename changed declaration types or mutability",
                ));
            }
            ids.insert(old.id.clone(), found.id.clone());
        }
    }
    for (path, module) in &project.modules {
        let new = &updated.modules[path].semantic;
        let symbols: BTreeMap<_, _> = new.symbols.iter().map(|s| (&s.id, s)).collect();
        if !module
            .semantic
            .symbols
            .iter()
            .filter(|s| s.kind != SymbolKind::Builtin)
            .all(|old| crate::types::mapped_symbol(old, symbols[&ids[&old.id]], &ids))
            || !crate::types::mapped_records(&module.semantic.records, &new.records, &ids)
            || !crate::types::mapped_enums(&module.semantic.enums, &new.enums, &ids)
        {
            return Err(fail(
                "E0406",
                "rename changed declaration types or record structure",
            ));
        }
    }
    for (path, module) in &project.modules {
        if !crate::types::mapped_propagations(
            &module.semantic.propagations,
            &updated.modules[path].semantic.propagations,
            &ids,
            |at| offset(path, at),
        ) {
            return Err(fail("E0406", "rename changed error propagation contracts"));
        }
    }
    for (path, module) in &project.modules {
        if !crate::types::mapped_closures(
            &module.semantic.closures,
            &updated.modules[path].semantic.closures,
            &ids,
            |at| offset(path, at),
        ) {
            return Err(fail("E0406", "rename changed closure capture contracts"));
        }
        if !crate::types::mapped_resources(
            &module.semantic.resource_scopes,
            &updated.modules[path].semantic.resource_scopes,
            &ids,
            |at| offset(path, at),
        ) {
            return Err(fail("E0406", "rename changed resource lifetime contracts"));
        }
    }
    for (path, module) in &project.modules {
        let new = &updated.modules[path].semantic.references;
        let references: BTreeMap<_, _> = new
            .iter()
            .map(|r| (r.span.start, (r.symbol_id.as_str(), r.role.as_str())))
            .collect();
        if module.semantic.references.len() != new.len() {
            return Err(fail("E0406", "rename changed reference structure"));
        }
        for old in &module.semantic.references {
            if references.get(&offset(path, old.span.start))
                != Some(&(ids[&old.symbol_id].as_str(), old.role.as_str()))
            {
                return Err(fail("E0406", "rename would change reference bindings"));
            }
        }
    }
    Ok(ProjectRenamePreview {
        schema_version: protocol::PROJECT_RENAME_PREVIEW_SCHEMA.into(),
        symbol_id: request.symbol_id.clone(),
        base_sources,
        new_sources,
        edits: sites
            .into_iter()
            .map(|(path, span)| ProjectTextEdit {
                path,
                span,
                replacement: request.new_name.clone(),
            })
            .collect(),
        validation:
            "all_modules_reparsed, type_checked, declaration_types_and_reference_bindings_preserved"
                .into(),
    })
}
