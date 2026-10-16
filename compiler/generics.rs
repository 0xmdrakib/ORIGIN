//! Source-type adapter for bounded, transactional generic inference.
use crate::{
    diagnostic::{Diagnostic, Span},
    semantic::Symbol,
    syntax::Type,
    type_terms as terms,
};
use std::{cell::Cell, collections::BTreeMap};

pub(crate) struct Catalog {
    universe: terms::Universe,
    remaining_work: Cell<u64>,
    nominal: BTreeMap<String, Type>,
    parameters: BTreeMap<(String, u16), Type>,
}
impl Catalog {
    pub fn new(symbols: impl IntoIterator<Item = Symbol>) -> Self {
        let mut headers = BTreeMap::new();
        let mut nominal = BTreeMap::new();
        let mut parameters = BTreeMap::new();
        for symbol in symbols {
            let kind = match symbol.kind {
                crate::semantic::SymbolKind::Record => terms::DeclarationKind::Record,
                crate::semantic::SymbolKind::Enum => terms::DeclarationKind::Enum,
                crate::semantic::SymbolKind::Opaque => terms::DeclarationKind::Opaque,
                crate::semantic::SymbolKind::Resource => terms::DeclarationKind::Resource,
                crate::semantic::SymbolKind::Function => terms::DeclarationKind::Function,
                _ => continue,
            };
            for parameter in &symbol.type_parameters {
                let Type::Parameter { owner, index, .. } = parameter else {
                    unreachable!()
                };
                parameters.insert((owner.clone(), *index), parameter.clone());
            }
            if kind != terms::DeclarationKind::Function {
                nominal.insert(
                    symbol.id.clone(),
                    symbol.ty.clone().expect("nominal header"),
                );
            }
            headers.insert(
                symbol.id.clone(),
                terms::Header {
                    id: symbol.id,
                    kind,
                    parameters: symbol.type_parameters.len() as u16,
                },
            );
        }
        Self {
            remaining_work: Cell::new(1_000_000),
            universe: terms::Universe::new(headers.into_values()).expect("checked unique headers"),
            nominal,
            parameters,
        }
    }
    fn encode(ty: &Type) -> terms::Term {
        match ty {
            Type::Int => terms::scalar(terms::Scalar::Int),
            Type::Bool => terms::scalar(terms::Scalar::Bool),
            Type::Text => terms::scalar(terms::Scalar::Text),
            Type::Unit => terms::scalar(terms::Scalar::Unit),
            Type::List(t) => terms::list(Self::encode(t)),
            Type::Function { parameters, result } => terms::function(
                parameters.iter().map(Self::encode).collect(),
                Self::encode(result),
            ),
            Type::Record { id, arguments, .. } | Type::Enum { id, arguments, .. } => {
                terms::nominal(id, arguments.iter().map(Self::encode).collect())
            }
            Type::Opaque { id, .. } | Type::Resource { id, .. } => terms::nominal(id, Vec::new()),
            Type::Parameter { owner, index, .. } => terms::parameter(owner, *index),
            Type::Named { .. } => unreachable!("inference accepts resolved types only"),
        }
    }
    fn decode(
        &self,
        term: &terms::Term,
        depth: usize,
        work: &mut usize,
    ) -> Result<Type, terms::Error> {
        *work = work.checked_sub(1).ok_or(terms::Error::WorkLimit)?;
        if depth > 32 {
            return Err(terms::Error::DepthLimit);
        }
        Ok(match term.as_ref() {
            terms::Node::Scalar(s) => match s {
                terms::Scalar::Int => Type::Int,
                terms::Scalar::Bool => Type::Bool,
                terms::Scalar::Text => Type::Text,
                terms::Scalar::Unit => Type::Unit,
            },
            terms::Node::List(t) => Type::List(Box::new(self.decode(t, depth + 1, work)?)),
            terms::Node::Function { parameters, result } => Type::Function {
                parameters: parameters
                    .iter()
                    .map(|t| self.decode(t, depth + 1, work))
                    .collect::<Result<_, _>>()?,
                result: Box::new(self.decode(result, depth + 1, work)?),
            },
            terms::Node::Nominal {
                declaration,
                arguments,
            } => {
                let args = arguments
                    .iter()
                    .map(|t| self.decode(t, depth + 1, work))
                    .collect::<Result<Vec<_>, _>>()?;
                match &self.nominal[declaration] {
                    Type::Record { id, name, .. } => Type::Record {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: args,
                    },
                    Type::Enum { id, name, .. } => Type::Enum {
                        id: id.clone(),
                        name: name.clone(),
                        arguments: args,
                    },
                    Type::Resource { id, name } => Type::Resource {
                        id: id.clone(),
                        name: name.clone(),
                    },
                    Type::Opaque { id, name } => Type::Opaque {
                        id: id.clone(),
                        name: name.clone(),
                    },
                    _ => unreachable!(),
                }
            }
            terms::Node::Parameter(p) => self.parameters[&(p.owner.clone(), p.index)].clone(),
            terms::Node::Variable(_) => {
                unreachable!("normalized inference cannot contain variables")
            }
        })
    }
    /// Constraints are hints only. The caller checks every source expression after
    /// instantiation, preserving diagnostics and semantic reference provenance.
    pub fn infer(
        &self,
        symbol: &Symbol,
        explicit: Option<&[Type]>,
        constraints: &[(Type, Type)],
        span: Span,
    ) -> Result<Vec<Type>, Diagnostic> {
        let run = || -> Result<Vec<Type>, terms::Error> {
            let available = self.remaining_work.get();
            if available == 0 {
                return Err(terms::Error::WorkLimit);
            }
            let budget = available.min(65_536);
            let mut solver = terms::Unifier::new(
                &self.universe,
                terms::Limits {
                    depth: 32,
                    work: budget,
                },
            )?;
            let mut expansion_work = 0;
            let mut expansion_initial = 0;
            let result = (|| {
                let explicit = explicit.map(|a| a.iter().map(Self::encode).collect::<Vec<_>>());
                let templates: Vec<_> = symbol
                    .type_parameters
                    .iter()
                    .map(Self::encode)
                    .chain(constraints.iter().map(|(t, _)| Self::encode(t)))
                    .collect();
                let instantiated =
                    solver.instantiate(&symbol.id, &templates, explicit.as_deref())?;
                let count = symbol.type_parameters.len();
                let pairs: Vec<_> = instantiated[count..]
                    .iter()
                    .zip(constraints)
                    .map(|(template, (_, actual))| (template.clone(), Self::encode(actual)))
                    .collect();
                solver.unify(&pairs)?;
                let normalized = instantiated[..count]
                    .iter()
                    .map(|t| solver.normalize(t))
                    .collect::<Result<Vec<_>, _>>()?;
                expansion_initial = available
                    .saturating_sub(budget - solver.remaining_work())
                    .min(crate::analysis::TYPE_NODES as u64)
                    as usize;
                expansion_work = expansion_initial;
                normalized
                    .iter()
                    .map(|t| self.decode(t, 0, &mut expansion_work))
                    .collect()
            })();
            let spent =
                budget - solver.remaining_work() + (expansion_initial - expansion_work) as u64;
            self.remaining_work.set(available.saturating_sub(spent));
            result
        };
        run().map_err(|error| {
            let (code, message) = match error {
                terms::Error::Ambiguous => (
                    "E0242",
                    "cannot infer every type argument; provide ::<...> or a type annotation",
                ),
                terms::Error::DepthLimit | terms::Error::WorkLimit => (
                    "E0243",
                    "generic inference exceeds type depth or work limit",
                ),
                terms::Error::Arity => ("E0240", "incorrect number of explicit type arguments"),
                _ => (
                    "E0203",
                    "generic type arguments conflict with argument or result types",
                ),
            };
            Diagnostic::new(code, message, span)
        })
    }
}
