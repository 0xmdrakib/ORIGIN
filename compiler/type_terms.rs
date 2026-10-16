//! Bounded type-term kernel used by source generic inference.
//! Shared compiler type terms do not choose the language's value-memory model.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

pub type Term = Arc<Node>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scalar {
    Int,
    Bool,
    Text,
    Unit,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Parameter {
    pub owner: String,
    pub index: u16,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Variable {
    session: u64,
    index: u32,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Scalar(Scalar),
    List(Term),
    Function {
        parameters: Vec<Term>,
        result: Term,
    },
    Nominal {
        declaration: String,
        arguments: Vec<Term>,
    },
    Parameter(Parameter),
    Variable(Variable),
}
pub fn scalar(value: Scalar) -> Term {
    Arc::new(Node::Scalar(value))
}
pub fn list(element: Term) -> Term {
    Arc::new(Node::List(element))
}
pub fn function(parameters: Vec<Term>, result: Term) -> Term {
    Arc::new(Node::Function { parameters, result })
}
pub fn nominal(declaration: &str, arguments: Vec<Term>) -> Term {
    Arc::new(Node::Nominal {
        declaration: declaration.into(),
        arguments,
    })
}
pub fn parameter(owner: &str, index: u16) -> Term {
    Arc::new(Node::Parameter(Parameter {
        owner: owner.into(),
        index,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarationKind {
    Record,
    Enum,
    Opaque,
    Resource,
    Function,
}
#[derive(Debug, Clone)]
pub struct Header {
    pub id: String,
    pub kind: DeclarationKind,
    pub parameters: u16,
}
#[derive(Debug, Default)]
pub struct Universe {
    headers: BTreeMap<String, Header>,
}
impl Universe {
    pub fn new(headers: impl IntoIterator<Item = Header>) -> Result<Self, Error> {
        let mut result = Self::default();
        for header in headers {
            if header.id.is_empty() || header.parameters > 32 {
                return Err(Error::InvalidHeader);
            }
            if result.headers.contains_key(&header.id) {
                return Err(Error::DuplicateHeader);
            }
            result.headers.insert(header.id.clone(), header);
        }
        Ok(result)
    }
    fn header(&self, id: &str) -> Result<&Header, Error> {
        self.headers.get(id).ok_or(Error::UnknownDeclaration)
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub depth: u16,
    pub work: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            depth: 32,
            work: 65_536,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidHeader,
    DuplicateHeader,
    InvalidLimits,
    UnknownDeclaration,
    Arity,
    NotADataType,
    InvalidParameter,
    ForeignVariable,
    VariableLimit,
    TemplateVariable,
    Ambiguous,
    RigidParameter,
    Mismatch,
    OccursCheck,
    DepthLimit,
    WorkLimit,
}
struct Budget {
    depth: u16,
    remaining: u64,
    aliases: Bindings,
}
impl Budget {
    fn step(&mut self, depth: u16) -> Result<(), Error> {
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::WorkLimit)?;
        if depth > self.depth {
            return Err(Error::DepthLimit);
        }
        Ok(())
    }
}
type Bindings = BTreeMap<Variable, Term>;
pub struct Unifier<'a> {
    universe: &'a Universe,
    session: u64,
    next: u32,
    bindings: Bindings,
    limits: Limits,
    remaining: u64,
}
impl<'a> Unifier<'a> {
    pub fn new(universe: &'a Universe, limits: Limits) -> Result<Self, Error> {
        if limits.depth == 0 || limits.depth > 128 || limits.work == 0 || limits.work > 1_000_000 {
            return Err(Error::InvalidLimits);
        }
        static SESSION: AtomicU64 = AtomicU64::new(1);
        let session = SESSION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| Error::VariableLimit)?;
        Ok(Self {
            universe,
            session,
            next: 0,
            bindings: BTreeMap::new(),
            limits,
            remaining: limits.work,
        })
    }
    pub fn remaining_work(&self) -> u64 {
        self.remaining
    }
    pub fn binding_count(&self) -> usize {
        self.bindings.len()
    }
    pub fn fresh(&mut self) -> Result<Term, Error> {
        self.remaining = self.remaining.checked_sub(1).ok_or(Error::WorkLimit)?;
        let next = self.next.checked_add(1).ok_or(Error::VariableLimit)?;
        let value = Arc::new(Node::Variable(Variable {
            session: self.session,
            index: self.next,
        }));
        self.next = next;
        Ok(value)
    }
    fn budget<T>(
        &mut self,
        work: impl FnOnce(&Self, &mut Budget) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut budget = Budget {
            depth: self.limits.depth,
            remaining: self.remaining,
            aliases: Bindings::new(),
        };
        let result = work(self, &mut budget);
        // Failed attempts consume work even though their type bindings roll back.
        self.remaining = budget.remaining;
        result
    }
    fn variable(&self, variable: Variable) -> Result<(), Error> {
        if variable.session != self.session || variable.index >= self.next {
            Err(Error::ForeignVariable)
        } else {
            Ok(())
        }
    }
    fn prune(
        &self,
        term: &Term,
        staged: &Bindings,
        budget: &mut Budget,
        depth: u16,
    ) -> Result<Term, Error> {
        let mut term = term.clone();
        let mut path = Vec::new();
        loop {
            budget.step(depth)?;
            let Node::Variable(variable) = term.as_ref() else {
                break;
            };
            self.variable(*variable)?;
            let Some(bound) = budget
                .aliases
                .get(variable)
                .or_else(|| staged.get(variable))
                .or_else(|| self.bindings.get(variable))
            else {
                break;
            };
            path.push(*variable);
            term = bound.clone();
        }
        for variable in path {
            budget.aliases.insert(variable, term.clone());
        }
        Ok(term)
    }
    fn validate(
        &self,
        term: &Term,
        staged: &Bindings,
        budget: &mut Budget,
        template: bool,
        ground: bool,
    ) -> Result<(), Error> {
        let mut stack = vec![(term.clone(), 0)];
        let mut visited = BTreeMap::new();
        while let Some((term, depth)) = stack.pop() {
            if template && matches!(term.as_ref(), Node::Variable(_)) {
                budget.step(depth)?;
                return Err(Error::TemplateVariable);
            }
            let term = self.prune(&term, staged, budget, depth)?;
            let pointer = Arc::as_ptr(&term);
            if visited.get(&pointer).is_some_and(|old| *old >= depth) {
                continue;
            }
            visited.insert(pointer, depth);
            match term.as_ref() {
                Node::Scalar(_) => {}
                Node::List(element) => stack.push((element.clone(), depth + 1)),
                Node::Function { parameters, result } => {
                    if parameters.len() > 32 {
                        return Err(Error::Arity);
                    }
                    stack.push((result.clone(), depth + 1));
                    stack.extend(parameters.iter().map(|t| (t.clone(), depth + 1)));
                }
                Node::Nominal {
                    declaration,
                    arguments,
                } => {
                    let header = self.universe.header(declaration)?;
                    if header.kind == DeclarationKind::Function {
                        return Err(Error::NotADataType);
                    }
                    if arguments.len() != usize::from(header.parameters) {
                        return Err(Error::Arity);
                    }
                    stack.extend(arguments.iter().map(|arg| (arg.clone(), depth + 1)));
                }
                Node::Parameter(parameter) => {
                    if parameter.index >= self.universe.header(&parameter.owner)?.parameters {
                        return Err(Error::InvalidParameter);
                    }
                    if ground {
                        return Err(Error::RigidParameter);
                    }
                }
                Node::Variable(_) if template => return Err(Error::TemplateVariable),
                Node::Variable(_) if ground => return Err(Error::Ambiguous),
                Node::Variable(_) => {}
            }
        }
        Ok(())
    }
    fn occurs(
        &self,
        variable: Variable,
        term: &Term,
        staged: &Bindings,
        budget: &mut Budget,
        depth: u16,
    ) -> Result<bool, Error> {
        let mut stack = vec![(term.clone(), depth)];
        let mut visited = BTreeSet::new();
        while let Some((term, depth)) = stack.pop() {
            let term = self.prune(&term, staged, budget, depth)?;
            if !visited.insert(Arc::as_ptr(&term)) {
                continue;
            }
            match term.as_ref() {
                Node::Variable(found) if *found == variable => return Ok(true),
                Node::List(element) => stack.push((element.clone(), depth + 1)),
                Node::Function { parameters, result } => {
                    stack.push((result.clone(), depth + 1));
                    stack.extend(parameters.iter().map(|t| (t.clone(), depth + 1)));
                }
                Node::Nominal { arguments, .. } => {
                    stack.extend(arguments.iter().map(|a| (a.clone(), depth + 1)))
                }
                _ => {}
            }
        }
        Ok(false)
    }
    /// All constraints in one call commit together, or none do.
    pub fn unify(&mut self, pairs: &[(Term, Term)]) -> Result<(), Error> {
        let staged = self.budget(|this, budget| {
            let mut staged = Bindings::new();
            for (a, b) in pairs {
                this.validate(a, &staged, budget, false, false)?;
                this.validate(b, &staged, budget, false, false)?;
            }
            let mut pending: Vec<_> = pairs
                .iter()
                .rev()
                .map(|(a, b)| (a.clone(), b.clone(), 0))
                .collect();
            while let Some((a, b, depth)) = pending.pop() {
                let a = this.prune(&a, &staged, budget, depth)?;
                let b = this.prune(&b, &staged, budget, depth)?;
                if Arc::ptr_eq(&a, &b) {
                    continue;
                }
                match (a.as_ref(), b.as_ref()) {
                    (Node::Variable(a), Node::Variable(b)) if a == b => {}
                    (Node::Variable(variable), _) | (_, Node::Variable(variable)) => {
                        let target = if matches!(a.as_ref(),Node::Variable(v) if v==variable) {
                            &b
                        } else {
                            &a
                        };
                        if this.occurs(*variable, target, &staged, budget, depth)? {
                            return Err(Error::OccursCheck);
                        }
                        staged.insert(*variable, target.clone());
                    }
                    (Node::Scalar(a), Node::Scalar(b)) if a == b => {}
                    (Node::Parameter(a), Node::Parameter(b)) if a == b => {}
                    (Node::List(a), Node::List(b)) => {
                        pending.push((a.clone(), b.clone(), depth + 1))
                    }
                    (
                        Node::Function {
                            parameters: a,
                            result: ar,
                        },
                        Node::Function {
                            parameters: b,
                            result: br,
                        },
                    ) if a.len() == b.len() => {
                        pending.push((ar.clone(), br.clone(), depth + 1));
                        pending.extend(
                            a.iter()
                                .zip(b)
                                .rev()
                                .map(|(a, b)| (a.clone(), b.clone(), depth + 1)),
                        );
                    }
                    (
                        Node::Nominal {
                            declaration: a,
                            arguments: aa,
                        },
                        Node::Nominal {
                            declaration: b,
                            arguments: bb,
                        },
                    ) if a == b && aa.len() == bb.len() => {
                        pending.extend(
                            aa.iter()
                                .zip(bb)
                                .rev()
                                .map(|(a, b)| (a.clone(), b.clone(), depth + 1)),
                        );
                    }
                    _ => return Err(Error::Mismatch),
                }
            }
            for (a, b) in pairs {
                this.validate(a, &staged, budget, false, false)?;
                this.validate(b, &staged, budget, false, false)?;
            }
            Ok(staged)
        })?;
        self.bindings.extend(staged);
        Ok(())
    }
    fn rewrite(
        &self,
        term: &Term,
        budget: &mut Budget,
        depth: u16,
        replacement: Option<(&str, &[Term])>,
        resolve: bool,
        memo: &mut BTreeMap<*const Node, Term>,
    ) -> Result<Term, Error> {
        let term = if resolve {
            self.prune(term, &Bindings::new(), budget, depth)?
        } else {
            budget.step(depth)?;
            term.clone()
        };
        let pointer = Arc::as_ptr(&term);
        if let Some(result) = memo.get(&pointer) {
            return Ok(result.clone());
        }
        let result = match term.as_ref() {
            Node::Parameter(p) if replacement.is_some_and(|(owner, _)| owner == p.owner) => {
                replacement.expect("matching replacement").1[usize::from(p.index)].clone()
            }
            Node::Variable(_) if resolve => return Err(Error::Ambiguous),
            Node::List(element) => {
                list(self.rewrite(element, budget, depth + 1, replacement, resolve, memo)?)
            }
            Node::Function { parameters, result } => function(
                parameters
                    .iter()
                    .map(|t| self.rewrite(t, budget, depth + 1, replacement, resolve, memo))
                    .collect::<Result<_, _>>()?,
                self.rewrite(result, budget, depth + 1, replacement, resolve, memo)?,
            ),
            Node::Nominal {
                declaration,
                arguments,
            } => nominal(
                declaration,
                arguments
                    .iter()
                    .map(|a| self.rewrite(a, budget, depth + 1, replacement, resolve, memo))
                    .collect::<Result<_, _>>()?,
            ),
            _ => term.clone(),
        };
        memo.insert(pointer, result.clone());
        Ok(result)
    }
    /// Substitute this declaration's rigid parameters only. Missing explicit
    /// arguments receive fresh inference variables; foreign rigid owners remain.
    pub fn instantiate(
        &mut self,
        owner: &str,
        templates: &[Term],
        arguments: Option<&[Term]>,
    ) -> Result<Vec<Term>, Error> {
        let arity = usize::from(self.universe.header(owner)?.parameters);
        if arguments.is_some_and(|args| args.len() != arity) {
            return Err(Error::Arity);
        }
        let arguments = match arguments {
            Some(args) => args.to_vec(),
            None => (0..arity).map(|_| self.fresh()).collect::<Result<_, _>>()?,
        };
        self.budget(|this, budget| {
            for term in templates {
                this.validate(term, &Bindings::new(), budget, true, false)?;
            }
            for arg in &arguments {
                this.validate(arg, &Bindings::new(), budget, false, false)?;
            }
            let mut memo = BTreeMap::new();
            let result: Vec<_> = templates
                .iter()
                .map(|term| {
                    this.rewrite(term, budget, 0, Some((owner, &arguments)), false, &mut memo)
                })
                .collect::<Result<_, _>>()?;
            for term in &result {
                this.validate(term, &Bindings::new(), budget, false, false)?;
            }
            Ok(result)
        })
    }
    /// Normalize an inferred type; unresolved variables are errors. Rigid
    /// parameters may remain while checking a universally quantified body.
    pub fn normalize(&mut self, term: &Term) -> Result<Term, Error> {
        self.budget(|this, budget| {
            this.validate(term, &Bindings::new(), budget, false, false)?;
            let result = this.rewrite(term, budget, 0, None, true, &mut BTreeMap::new())?;
            this.validate(&result, &Bindings::new(), budget, false, false)?;
            Ok(result)
        })
    }
    pub fn ground(&mut self, term: &Term) -> Result<Term, Error> {
        let result = self.normalize(term)?;
        self.budget(|this, budget| this.validate(&result, &Bindings::new(), budget, false, true))?;
        Ok(result)
    }
}
