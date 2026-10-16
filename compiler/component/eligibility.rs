use super::*;
use crate::{
    diagnostic::Diagnostic,
    effects::EffectReport,
    ir::{DeclarationKind, FunctionKind, Operation, ParameterId, TypeId, TypeNode},
};
use std::collections::BTreeMap;

// Small canonical keys share argument subgraphs; cloning a key never expands a
// diamond of nested generic applications into an exponential owned type tree.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Int,
    Bool,
    Text,
    Unit,
    List(u32),
    Nominal(u32, Vec<u32>),
}
struct Builder<'a> {
    doc: &'a ir::Document,
    limits: Limits,
    location: ir::Location,
    work: usize,
    keys: Vec<Key>,
    interned: BTreeMap<Key, u32>,
    ids: BTreeMap<u32, u32>,
    types: Vec<Option<ManifestType>>,
    pending: Vec<u32>,
}
impl Builder<'_> {
    fn error(&self, message: impl Into<String>) -> Error {
        Error {
            path: self.doc.sources[self.location.source.0 as usize]
                .path
                .clone(),
            diagnostic: Diagnostic::new("E0810", message, self.location.span),
        }
    }
    fn tick(&mut self) -> Result<(), Error> {
        self.work = self
            .work
            .checked_add(1)
            .ok_or_else(|| self.error("component descriptor work capacity exceeded"))?;
        if self.work > self.limits.descriptor_work {
            return Err(self.error("component descriptor work capacity exceeded"));
        }
        Ok(())
    }
    fn intern(&mut self, key: Key) -> Result<u32, Error> {
        self.tick()?;
        if let Some(id) = self.interned.get(&key) {
            return Ok(*id);
        }
        if self.keys.len() >= self.limits.descriptor_nodes {
            return Err(self.error("component descriptor node capacity exceeded"));
        }
        let id = self.keys.len() as u32;
        self.keys.push(key.clone());
        self.interned.insert(key, id);
        Ok(id)
    }
    fn resolve(
        &mut self,
        ty: TypeId,
        env: &BTreeMap<ParameterId, u32>,
        depth: usize,
    ) -> Result<u32, Error> {
        self.tick()?;
        if depth > 64 {
            return Err(self.error("component concrete type nesting exceeds 64"));
        }
        let key =
            match &self.doc.types[ty.0 as usize] {
                TypeNode::Int => Key::Int,
                TypeNode::Bool => Key::Bool,
                TypeNode::Text => Key::Text,
                TypeNode::Unit => Key::Unit,
                TypeNode::Function { .. } => {
                    return Err(self.error("component data cannot contain Fn values"));
                }
                TypeNode::Parameter { parameter } => {
                    return env.get(parameter).copied().ok_or_else(|| {
                        self.error("component export has an unbound type parameter")
                    });
                }
                TypeNode::List { element } => {
                    let element = self.resolve(*element, env, depth + 1)?;
                    Key::List(element)
                }
                TypeNode::Nominal {
                    declaration,
                    arguments,
                } => {
                    let decl = &self.doc.declarations[declaration.0 as usize];
                    if matches!(
                        decl.kind,
                        DeclarationKind::Opaque | DeclarationKind::Resource
                    ) {
                        return Err(self
                            .error("component data cannot contain opaque authority or resources"));
                    }
                    let declaration = declaration.0;
                    let arguments = arguments.clone();
                    let mut resolved = Vec::with_capacity(arguments.len());
                    for argument in arguments {
                        resolved.push(self.resolve(argument, env, depth + 1)?);
                    }
                    Key::Nominal(declaration, resolved)
                }
            };
        self.intern(key)
    }
    fn nominal(&self, key: u32, kind: DeclarationKind, label: &str) -> Result<(), Error> {
        match &self.keys[key as usize] {
            Key::Nominal(declaration, _)
                if self.doc.declarations[*declaration as usize].kind == kind =>
            {
                Ok(())
            }
            _ => Err(self.error(format!("component {label} must be a nominal {kind:?}"))),
        }
    }
    fn result(&self, key: u32) -> Result<(u32, u32), Error> {
        if let Key::Nominal(declaration, arguments) = &self.keys[key as usize] {
            let decl = &self.doc.declarations[*declaration as usize];
            if decl.symbol == crate::stdlib::result_id()
                && decl.kind == DeclarationKind::Enum
                && arguments.len() == 2
            {
                return Ok((arguments[0], arguments[1]));
            }
        }
        Err(self.error("component role must return canonical std:result.Result<T, UiError>"))
    }
    fn field(
        &mut self,
        field: ir::FieldId,
        env: &BTreeMap<ParameterId, u32>,
    ) -> Result<DataField, Error> {
        self.tick()?;
        let field = self.doc.fields[field.0 as usize].clone();
        let previous = self.location;
        self.location = field.location;
        let resolved = self.resolve(field.ty, env, 0);
        self.location = previous;
        let key = resolved?;
        Ok(DataField {
            name: field.name,
            type_id: self.allocate(key)?.to_string(),
        })
    }
    fn allocate(&mut self, key: u32) -> Result<u32, Error> {
        self.tick()?;
        if let Some(id) = self.ids.get(&key) {
            return Ok(*id);
        }
        if self.types.len() >= self.limits.descriptor_nodes {
            return Err(self.error("component descriptor node capacity exceeded"));
        }
        let id = self.types.len() as u32;
        self.ids.insert(key, id);
        self.types.push(None);
        self.pending.push(key);
        Ok(id)
    }
    fn build(&mut self, key: u32) -> Result<u32, Error> {
        let root = self.allocate(key)?;
        // Iterative descriptor expansion bounds recursive nominal/generic
        // graphs without consuming one Rust frame per descriptor.
        while let Some(key) = self.pending.pop() {
            self.tick()?;
            let id = self.ids[&key];
            let value = self.expand(key, id)?;
            self.types[id as usize] = Some(value);
        }
        Ok(root)
    }
    fn expand(&mut self, key: u32, id: u32) -> Result<ManifestType, Error> {
        let spelling = id.to_string();
        let value = match self.keys[key as usize].clone() {
            Key::Int => ManifestType::Int { id: spelling },
            Key::Bool => ManifestType::Bool { id: spelling },
            Key::Text => ManifestType::Text { id: spelling },
            Key::Unit => ManifestType::Unit { id: spelling },
            Key::List(element) => ManifestType::List {
                id: spelling,
                element: self.allocate(element)?.to_string(),
            },
            Key::Nominal(declaration, arguments) => {
                let decl = self.doc.declarations[declaration as usize].clone();
                if decl.parameters.len() != arguments.len() {
                    return Err(self.error("component nominal argument arity mismatch"));
                }
                let env: BTreeMap<_, _> = decl
                    .parameters
                    .iter()
                    .copied()
                    .zip(arguments.iter().copied())
                    .collect();
                let mut argument_ids = Vec::new();
                for argument in arguments {
                    argument_ids.push(self.allocate(argument)?.to_string());
                }
                match decl.kind {
                    DeclarationKind::Record => {
                        let mut fields = Vec::new();
                        for field in decl.fields {
                            fields.push(self.field(field, &env)?);
                        }
                        ManifestType::Record {
                            id: spelling,
                            declaration: declaration.to_string(),
                            arguments: argument_ids,
                            runtime_name: decl.runtime_name,
                            fields,
                        }
                    }
                    DeclarationKind::Enum => {
                        let mut variants = Vec::new();
                        for variant in decl.variants {
                            self.tick()?;
                            let variant = self.doc.variants[variant.0 as usize].clone();
                            let mut fields = Vec::new();
                            for field in variant.fields {
                                fields.push(self.field(field, &env)?);
                            }
                            variants.push(DataVariant {
                                name: variant.name,
                                fields,
                            });
                        }
                        ManifestType::Enum {
                            id: spelling,
                            declaration: declaration.to_string(),
                            arguments: argument_ids,
                            runtime_name: decl.runtime_name,
                            variants,
                        }
                    }
                    _ => {
                        return Err(self
                            .error("component data cannot contain opaque authority or resources"));
                    }
                }
            }
        };
        Ok(value)
    }
}

pub(super) fn check(
    doc: &ir::Document,
    effects: &EffectReport,
    limits: Limits,
) -> Result<Manifest, Error> {
    let mut b = Builder {
        doc,
        limits,
        location: ir::Location {
            source: doc.entry,
            span: Span::new(0, 0),
        },
        work: 0,
        keys: Vec::new(),
        interned: BTreeMap::new(),
        ids: BTreeMap::new(),
        types: Vec::new(),
        pending: Vec::new(),
    };
    let maximum = Limits::default();
    if limits.descriptor_nodes > maximum.descriptor_nodes
        || limits.descriptor_work > maximum.descriptor_work
        || limits.source_bytes > maximum.source_bytes
    {
        return Err(b.error("component host limits must not exceed the profile maximum"));
    }
    if !matches!(&doc.nodes[doc.functions[doc.script.0 as usize].body.0 as usize].operation, Operation::Block { statements, .. } if statements.is_empty())
    {
        return Err(b.error(
            "component entry must contain declarations only; script statements are not executed",
        ));
    }
    let mut exports = Vec::new();
    let mut signatures = Vec::new();
    for role in Role::ALL {
        let matches: Vec<_> = doc
            .functions
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.kind == FunctionKind::Named
                    && f.location.source == doc.entry
                    && f.name == role.as_str()
            })
            .collect();
        if matches.len() != 1 {
            return Err(b.error(format!(
                "component entry requires exactly one named {} function",
                role.as_str()
            )));
        }
        let (function_id, function) = matches[0];
        b.location = function.location;
        if !function.generic_parameters.is_empty()
            || !function.captures.is_empty()
            || function.entry_only
            || function.resource_finalizer
        {
            return Err(b.error("component roles must be monomorphic ordinary named functions"));
        }
        let node = effects
            .nodes
            .iter()
            .find(|n| n.id == function.symbol)
            .ok_or_else(|| b.error("component export has no checked host-effect summary"))?;
        if !node.transitive.is_empty() {
            return Err(b.error(format!(
                "component {} reaches unsupported host effects: {:?}",
                role.as_str(),
                node.transitive
            )));
        }
        let TypeNode::Function { parameters, result } = &doc.types[function.signature.0 as usize]
        else {
            return Err(b.error("component role signature is not a function"));
        };
        let mut keys = Vec::new();
        for parameter in parameters {
            keys.push(b.resolve(*parameter, &BTreeMap::new(), 0)?);
        }
        let result = b.resolve(*result, &BTreeMap::new(), 0)?;
        let expected = match role {
            Role::Init => 1,
            Role::Update => 3,
            Role::View => 2,
        };
        if keys.len() != expected {
            return Err(b.error(format!(
                "component {} requires {expected} parameters",
                role.as_str()
            )));
        }
        signatures.push((keys, result));
        exports.push(ManifestExport {
            role,
            function: function_id.to_string(),
            symbol: function.symbol.clone(),
            path: doc.sources[function.location.source.0 as usize]
                .path
                .clone(),
            span: ManifestSpan {
                start: function.location.span.start.to_string(),
                end: function.location.span.end.to_string(),
            },
            parameters: Vec::new(),
            result: String::new(),
            transitive_effects: Vec::new(),
        });
    }
    let (state, error) = b.result(signatures[0].1)?;
    let (update_state, update_error) = b.result(signatures[1].1)?;
    let (view, view_error) = b.result(signatures[2].1)?;
    let props = signatures[0].0[0];
    let event = signatures[1].0[2];
    if signatures[1].0[..2] != [props, state]
        || signatures[2].0 != [props, state]
        || update_state != state
        || update_error != error
        || view_error != error
    {
        return Err(
            b.error("component role model identities or canonical Result errors do not agree")
        );
    }
    for (key, kind, label) in [
        (props, DeclarationKind::Record, "Props"),
        (state, DeclarationKind::Record, "State"),
        (event, DeclarationKind::Enum, "Event"),
        (view, DeclarationKind::Record, "View"),
        (error, DeclarationKind::Enum, "UiError"),
    ] {
        b.nominal(key, kind, label)?;
    }
    let models = Models {
        props: b.build(props)?.to_string(),
        state: b.build(state)?.to_string(),
        event: b.build(event)?.to_string(),
        view: b.build(view)?.to_string(),
        error: b.build(error)?.to_string(),
    };
    for (export, (parameters, result)) in exports.iter_mut().zip(signatures) {
        for parameter in parameters {
            export.parameters.push(b.build(parameter)?.to_string());
        }
        export.result = b.build(result)?.to_string();
    }
    let types = b
        .types
        .into_iter()
        .map(|ty| ty.expect("completed bounded descriptor"))
        .collect();
    Ok(Manifest {
        schema_version: MANIFEST_SCHEMA,
        host_abi: HOST_ABI,
        runtime_abi: RUNTIME_ABI,
        context: "project",
        entry: doc.sources[doc.entry.0 as usize].path.clone(),
        sources: doc.sources.clone(),
        models,
        types,
        exports,
        limits: ManifestLimits {
            descriptor_nodes: limits.descriptor_nodes.to_string(),
            descriptor_work: limits.descriptor_work.to_string(),
            source_bytes: limits.source_bytes.to_string(),
            request_bytes: crate::virtual_io::REQUEST_BYTES.to_string(),
            response_bytes: crate::wasm::RESPONSE_BYTES.to_string(),
            stack_bytes: crate::wasm::STACK_BYTES.to_string(),
            max_memory_bytes: crate::wasm::MAX_MEMORY_BYTES.to_string(),
            value_depth: "64".into(),
            value_nodes: "262144".into(),
        },
    })
}
