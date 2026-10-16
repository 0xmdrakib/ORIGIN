//! Conservative, closed host-effect analysis of a checked source snapshot.
//! This is a query, not an effect type system, grant or execution prediction.
use crate::{
    Compilation,
    builtins::Intrinsic,
    diagnostic::Span,
    project::ProjectCompilation,
    protocol,
    semantic::{SemanticModel, SymbolKind},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub const STANDALONE_PATH: &str = "<source>";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Effect {
    BufferedOutput = 1,
    FileRead = 2,
    FileCreate = 4,
    AuthorityRead = 8,
    AuthorityCreate = 16,
    AuthorityNarrow = 32,
    ResourceClose = 64,
    ResourceFinish = 128,
}
impl Effect {
    pub const ALL: [Self; 8] = [
        Self::BufferedOutput,
        Self::FileRead,
        Self::FileCreate,
        Self::AuthorityRead,
        Self::AuthorityCreate,
        Self::AuthorityNarrow,
        Self::ResourceClose,
        Self::ResourceFinish,
    ];

    fn intrinsic(intrinsic: Intrinsic) -> Option<Self> {
        match intrinsic {
            Intrinsic::Print => Some(Self::BufferedOutput),
            Intrinsic::IoRead
            | Intrinsic::FsReadText
            | Intrinsic::FsOpenRead
            | Intrinsic::FsReadLine => Some(Self::FileRead),
            Intrinsic::IoWriteNew
            | Intrinsic::FsWriteTextNew
            | Intrinsic::FsOpenWrite
            | Intrinsic::FsWriteText => Some(Self::FileCreate),
            Intrinsic::FsFinishWrite => Some(Self::ResourceFinish),
            Intrinsic::FsReadRoot => Some(Self::AuthorityRead),
            Intrinsic::FsCreateRoot => Some(Self::AuthorityCreate),
            Intrinsic::FsReadScope | Intrinsic::FsCreateScope => Some(Self::AuthorityNarrow),
            Intrinsic::Len
            | Intrinsic::Push
            | Intrinsic::Slice
            | Intrinsic::Range
            | Intrinsic::Split
            | Intrinsic::Join
            | Intrinsic::Trim
            | Intrinsic::ParseInt
            | Intrinsic::ToText
            | Intrinsic::Assert => None,
            Intrinsic::ListMap | Intrinsic::ListFilter | Intrinsic::ListFold => None,
        }
    }
    fn set(mask: u8) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|e| mask & *e as u8 != 0)
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantKind {
    Read,
    Create,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    Standalone,
    Project,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Script,
    Function,
    Closure,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CallSite {
    pub target: String,
    pub span: Span,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct IndirectCallSite {
    pub binding: String,
    pub span: Span,
    pub dispatch: Dispatch,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dispatch {
    ValueCall,
    NativeCallback,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthoritySource {
    None,
    Ambient,
    Entry,
    Argument,
    Resource,
}
impl AuthoritySource {
    fn intrinsic(intrinsic: Intrinsic) -> Self {
        match intrinsic {
            Intrinsic::IoRead | Intrinsic::IoWriteNew => Self::Ambient,
            Intrinsic::FsReadRoot | Intrinsic::FsCreateRoot => Self::Entry,
            Intrinsic::FsReadScope
            | Intrinsic::FsCreateScope
            | Intrinsic::FsReadText
            | Intrinsic::FsWriteTextNew
            | Intrinsic::FsOpenRead
            | Intrinsic::FsReadLine
            | Intrinsic::FsOpenWrite
            | Intrinsic::FsWriteText
            | Intrinsic::FsFinishWrite => Self::Argument,
            _ => Self::None,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectSite {
    pub target: String,
    pub span: Span,
    pub effect: Effect,
    pub authority: AuthoritySource,
    pub authority_argument: Option<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Node {
    pub id: String,
    pub path: String,
    pub name: String,
    pub kind: NodeKind,
    /// A function's name token. Script nodes have no declaration token.
    pub declaration: Option<Span>,
    pub entry_reachable: bool,
    pub direct: Vec<Effect>,
    pub transitive: Vec<Effect>,
    /// Source-ordered resolved calls to ORIGIN functions, including the bundle.
    pub calls: Vec<CallSite>,
    /// Every indirect site may call any report-wide address-taken target.
    pub indirect_calls: Vec<IndirectCallSite>,
    /// Source-ordered calls to the closed effectful intrinsic set.
    pub sites: Vec<EffectSite>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectReport {
    pub schema_version: String,
    pub context: Context,
    pub analysis: String,
    pub effect_universe: [Effect; 8],
    pub sources: BTreeMap<String, String>,
    pub entry_module: String,
    pub entry_node: String,
    /// Grant kinds which may be attempted; this query never supplies authority.
    pub potential_grants: Vec<GrantKind>,
    pub function_value_targets: Vec<String>,
    pub nodes: Vec<Node>,
}

struct Module<'a> {
    path: &'a str,
    source: &'a str,
    semantic: &'a SemanticModel,
}
pub(crate) fn standalone(compilation: &Compilation) -> EffectReport {
    analyze(
        Context::Standalone,
        STANDALONE_PATH,
        vec![Module {
            path: STANDALONE_PATH,
            source: compilation.source(),
            semantic: compilation.semantic(),
        }],
    )
}
pub(crate) fn project(compilation: &ProjectCompilation) -> EffectReport {
    analyze(
        Context::Project,
        compilation.entry(),
        compilation
            .modules()
            .iter()
            .map(|(path, m)| Module {
                path,
                source: &m.syntax().source,
                semantic: m.semantic(),
            })
            .collect(),
    )
}

fn analyze(context: Context, entry: &str, modules: Vec<Module<'_>>) -> EffectReport {
    let entry_node = if context == Context::Project {
        format!("{entry}#script")
    } else {
        "script".into()
    };
    let entry_owner = if context == Context::Project {
        format!("{entry}#module")
    } else {
        "module".into()
    };
    let mut nodes = vec![Node {
        id: entry_node.clone(),
        path: entry.into(),
        name: "<script>".into(),
        kind: NodeKind::Script,
        declaration: None,
        entry_reachable: false,
        direct: Vec::new(),
        transitive: Vec::new(),
        calls: Vec::new(),
        indirect_calls: Vec::new(),
        sites: Vec::new(),
    }];
    let mut symbols = BTreeMap::new();
    for module in &modules {
        for symbol in &module.semantic.symbols {
            symbols.insert(symbol.id.as_str(), symbol);
            if matches!(symbol.kind, SymbolKind::Function | SymbolKind::Closure) {
                nodes.push(Node {
                    id: symbol.id.clone(),
                    path: module.path.into(),
                    name: symbol.name.clone(),
                    kind: if symbol.kind == SymbolKind::Closure {
                        NodeKind::Closure
                    } else {
                        NodeKind::Function
                    },
                    declaration: Some(symbol.declaration),
                    entry_reachable: false,
                    direct: Vec::new(),
                    transitive: Vec::new(),
                    calls: Vec::new(),
                    indirect_calls: Vec::new(),
                    sites: Vec::new(),
                });
            }
        }
    }
    nodes.sort_by(|a, b| {
        (&a.path, a.declaration.map_or(0, |s| s.start), &a.id).cmp(&(
            &b.path,
            b.declaration.map_or(0, |s| s.start),
            &b.id,
        ))
    });
    let ids: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.clone(), i))
        .collect();
    let mut function_value_targets: BTreeSet<_> = modules
        .iter()
        .flat_map(|m| &m.semantic.references)
        .filter(|r| r.role == "function_value")
        .map(|r| r.symbol_id.clone())
        .collect();
    function_value_targets.extend(
        modules
            .iter()
            .flat_map(|m| &m.semantic.closures)
            .map(|c| c.symbol_id.clone()),
    );
    for module in &modules {
        for reference in module
            .semantic
            .references
            .iter()
            .filter(|r| r.role == "call" || r.role == "indirect_call" || r.role == "callback")
        {
            let owner = if reference.owner == entry_owner {
                &entry_node
            } else {
                &reference.owner
            };
            let node = &mut nodes[ids[owner]];
            if reference.role == "indirect_call" || reference.role == "callback" {
                node.indirect_calls.push(IndirectCallSite {
                    binding: reference.symbol_id.clone(),
                    span: reference.span,
                    dispatch: if reference.role == "callback" {
                        Dispatch::NativeCallback
                    } else {
                        Dispatch::ValueCall
                    },
                });
                continue;
            }
            let target = symbols[reference.symbol_id.as_str()];
            if let Some(contract) = &target.builtin {
                if let Some(effect) = Effect::intrinsic(contract.intrinsic) {
                    node.sites.push(EffectSite {
                        target: target.id.clone(),
                        span: reference.span,
                        effect,
                        authority: AuthoritySource::intrinsic(contract.intrinsic),
                        authority_argument: (AuthoritySource::intrinsic(contract.intrinsic)
                            == AuthoritySource::Argument)
                            .then_some(0),
                    });
                }
            } else {
                assert_eq!(
                    target.kind,
                    SymbolKind::Function,
                    "checked calls have callable targets"
                );
                node.calls.push(CallSite {
                    target: target.id.clone(),
                    span: reference.span,
                });
            }
        }
    }
    for module in &modules {
        for resource in &module.semantic.resource_scopes {
            let owner = if resource.owner == entry_owner {
                &entry_node
            } else {
                &resource.owner
            };
            nodes[ids[owner]].sites.push(EffectSite {
                target: resource.protocol.close_target().into(),
                span: resource.keyword,
                effect: Effect::ResourceClose,
                authority: AuthoritySource::Resource,
                authority_argument: None,
            });
        }
    }
    // Keep only direct edges. Materializing each node's transitive callee set
    // would make long chains quadratic in output size and memory.
    // One internal hub shares the global target union. Duplicating that set
    // per indirect caller would require quadratic graph storage.
    let hub = nodes.len();
    let mut edges = Vec::with_capacity(nodes.len() + 1);
    let mut callers = vec![Vec::new(); nodes.len() + 1];
    let mut masks = Vec::with_capacity(nodes.len() + 1);
    for (i, node) in nodes.iter_mut().enumerate() {
        node.sites.sort_by_key(|s| s.span.start);
        let direct = node
            .sites
            .iter()
            .fold(0, |mask, site| mask | site.effect as u8);
        node.direct = Effect::set(direct);
        masks.push(direct);
        let mut targets: BTreeSet<_> = node.calls.iter().map(|call| ids[&call.target]).collect();
        if !node.indirect_calls.is_empty() {
            targets.insert(hub);
        }
        for target in &targets {
            callers[*target].push(i);
        }
        edges.push(targets);
    }
    let shared_targets: BTreeSet<_> = function_value_targets
        .iter()
        .map(|target| ids[target])
        .collect();
    for target in &shared_targets {
        callers[*target].push(hub);
    }
    edges.push(shared_targets);
    masks.push(0);
    let mut queue: VecDeque<_> = masks
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (*m != 0).then_some(i))
        .collect();
    let mut queued: Vec<_> = masks.iter().map(|m| *m != 0).collect();
    while let Some(callee) = queue.pop_front() {
        queued[callee] = false;
        for caller in &callers[callee] {
            let next = masks[*caller] | masks[callee];
            if next != masks[*caller] {
                masks[*caller] = next;
                if !queued[*caller] {
                    queued[*caller] = true;
                    queue.push_back(*caller);
                }
            }
        }
    }
    let root = ids[&entry_node];
    let mut reachable = vec![root];
    let mut visited = vec![false; nodes.len() + 1];
    visited[root] = true;
    while let Some(caller) = reachable.pop() {
        for callee in &edges[caller] {
            if !visited[*callee] {
                visited[*callee] = true;
                reachable.push(*callee);
            }
        }
    }
    for (node, reachable) in nodes.iter_mut().zip(visited) {
        node.entry_reachable = reachable;
    }
    let potential_grants = [
        (
            Effect::FileRead as u8 | Effect::AuthorityRead as u8,
            GrantKind::Read,
        ),
        (
            Effect::FileCreate as u8 | Effect::AuthorityCreate as u8,
            GrantKind::Create,
        ),
    ]
    .into_iter()
    .filter_map(|(effect, grant)| (masks[root] & effect != 0).then_some(grant))
    .collect();
    for (node, mask) in nodes.iter_mut().zip(masks) {
        node.transitive = Effect::set(mask);
    }
    EffectReport {
        schema_version: protocol::EFFECTS_SCHEMA.into(),
        context,
        analysis: "conservative_syntactic_calls_and_callable_values".into(),
        effect_universe: Effect::ALL,
        sources: modules
            .into_iter()
            .map(|m| (m.path.into(), m.source.into()))
            .collect(),
        entry_module: entry.into(),
        entry_node,
        potential_grants,
        function_value_targets: function_value_targets.into_iter().collect(),
        nodes,
    }
}
