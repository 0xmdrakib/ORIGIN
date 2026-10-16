# Focused architectural research

Reviewed 2026-10-12 against the primary sources linked below. This is an initial architectural survey, not an exhaustive literature review, performance study, patent search or proof of novelty. Findings describe the source; recommendations and predicted costs are ORIGIN engineering judgments.

## Findings that affect the first prototype

| Work / primary source | Problem addressed and established principle | Limits / ORIGIN implication |
| --- | --- | --- |
| [rust-analyzer architecture](https://rust-analyzer.github.io/book/contributing/architecture.html) | Derives resolved semantic views from source; separates syntax, semantic analysis, IDE APIs and transport; uses snapshots and incremental queries | Much of semantic-native tooling has substantial precedent. Reuse the source/derived-state separation; the current prototype is neither incremental nor as error tolerant. Transport DTOs should eventually be separate from internal AST |
| [LSP rename specification](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.18/language/rename.md) | A client requests symbol rename and receives a WorkspaceEdit; invalid names can fail | Rename requests/previews are established. ORIGIN's exact-source precondition and binding checks are a testable protocol experiment, not evidence that LSP implementations lack comparable validation |
| [Tree-sitter introduction](https://tree-sitter.github.io/tree-sitter/) | Incremental concrete syntax and useful trees despite syntax errors | Parsing does not supply language-specific type/effect semantics. Handwritten parsing is sufficient now; compare CST engines when incomplete-source IDE work begins |
| [Rust ownership](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html) | Ownership rules allow memory management through compiler checks without a tracing collector | Adopting the principle requires explicit lifetime/aliasing rules and diagnostics; Rust implementation does not automatically confer ORIGIN-level ownership guarantees |
| [Zig memory reference](https://ziglang.org/documentation/master/#Memory) | Explicit allocator conventions expose allocation choices and manual resource control | Useful for predictable systems boundaries, but passing allocation concerns everywhere may burden scripts. This is a control model, not a borrowing proof |
| [Swift ARC guide](https://github.com/swiftlang/swift-book/blob/main/TSPL.docc/LanguageGuide/AutomaticReferenceCounting.md) | Class lifetimes use reference counts; weak/unowned relationships address strong cycles | Automatic reclamation still needs relationship semantics. Evaluate cycles, destruction, concurrency and retain/release costs before recommending ARC as a universal default |
| [Go GC guide](https://go.dev/doc/gc-guide) | GC design trades CPU work and heap usage, with tuning and memory-limit considerations | Tracing GC may ease shared graph programming but cannot be assumed to meet all real-time/resource constraints. ORIGIN needs its own measured workload and latency requirements |
| [Koka book](https://koka-lang.github.io/koka/doc/book.html) and [effect-types paper](https://arxiv.org/abs/1406.2061) | Type-level effects expose behavior; Koka also explores reference-count optimization and reuse | These are existing research directions, not ORIGIN inventions. Their benefits rely on semantic assumptions; interaction with mutation, FFI and concurrency needs experiments |
| [Julia performance tips](https://docs.julialang.org/en/v1.12/manual/performance-tips/) | Concrete inferred types and specialization affect performance; excessive specialization has compilation/code-size costs | Convenient syntax does not remove representation/dispatch costs. Do not assume all generic code should be monomorphized or that native compilation alone guarantees speed |
| [TypeScript compatibility](https://www.typescriptlang.org/docs/handbook/type-compatibility.html) | Structural compatibility improves JS-oriented usability; the guide explicitly describes intentional unsoundness | Borrow ergonomic lessons, not an unspecified claim of Rust-like guarantees. Static/dynamic/interop boundaries need defined checks |
| [Dafny guide](https://dafny.org/latest/OnlineTutorial/guide) | Preconditions, postconditions and invariants make selected obligations explicit and checkable | Contracts have precedent and carry specification/proof costs. Natural-language project intent is not an equivalent enforceable contract |
| [Kotlin coroutine basics](https://kotlinlang.org/docs/coroutines-basics.html) | Coroutine scopes organize concurrent work into parent/child lifetimes | Structured concurrency is an established direction. Cancellation/cleanup semantics must be specified with ORIGIN's eventual resource model |
| [Svelte overview](https://svelte.dev/docs/svelte/overview) | A compiler transforms declarative web components into browser JavaScript | Compiler-driven UI is established; ORIGIN must demonstrate a better integrated workflow or capability. Browser output remains a practical experiment boundary |
| [Cranelift](https://cranelift.dev/) | Existing native code-generation infrastructure | A backend does not choose ORIGIN's language semantics or eliminate lowering/ABI work. No ORIGIN-specific backend benchmark was run |
| [MLIR](https://mlir.llvm.org/) | Multi-level representations support transformations across abstraction levels | A useful reference for separating semantic and optimized layers; adopting its infrastructure has integration and maintenance costs that a scalar interpreter does not yet justify |
| [WebAssembly core specification](https://webassembly.github.io/spec/core/) | A formal portable execution target with validation/execution rules | Target validation does not prove source-level intent, ownership or application authorization. Host imports and representation mappings remain explicit design work |

The Swift rendered documentation required following its official source repository; the direct W3C Wasm URL failed, so the official WebAssembly specification site was used instead. The LSP landing page did not expose the relevant details in fetched text, so the official rename source document is cited. No unsupported external result is treated as verified.

## Critical assessment and competing interpretations

The clearest opportunity is precise, provider-independent compiler interaction that helps tools make smaller, validated changes. The hardest problems are persistent identity, incomplete-program analysis, multi-file consistency, contract coverage, resource/interop soundness and adoption. A new source language may not be necessary to obtain much of the proposed tooling value; a protocol layered over an existing language is the strongest counterproposal.

Test that counterproposal before claiming a breakthrough. The current rename is a baseline capability already common in IDEs. A defensible advantage would require more reliable changes under realistic constraints, better discoverability, lower review burden, or useful contracts/effects that existing interfaces do not expose conveniently. If no advantage appears, retain the research and reconsider whether the result belongs in a tool rather than a new language.

Scripting ease conflicts with predictable allocation and explicit capabilities when those details become mandatory everywhere. Rich dynamic UI dependencies conflict with static whole-program prediction. A single type system must balance inference, module contracts, generic specialization, diagnostics and dynamic interop. Native, browser, embedded and numerical targets impose incompatible platform facilities even if they share expression semantics. These are research constraints, not reasons to discard a domain.

## Memory-management comparison and experiment recommendation

The costs below are hypotheses to measure, not benchmark conclusions.

| Model | Ergonomics / safety mechanism | Performance / concurrency implications | Specification and interop cost |
| --- | --- | --- | --- |
| Ownership and borrowing | Compile-time alias/lifetime discipline; harder shared-graph authoring | Can avoid collector/retains; concurrent sharing needs defined ownership/atomic rules | High language/diagnostic cost; foreign lifetimes must be explicit |
| Regions / arenas | Bulk lifetime and easy temporary allocation; prevent escaping references | Predictable bulk release, possible retained dead objects; sharing needs region lifetime rules | Medium–high escape/type-system cost; APIs must expose region boundaries |
| ARC | Automatic shared lifetimes; cycles/weak edges require a rule | Retain/release work and destructor chains; cross-thread counts can add synchronization | Medium–high cycle/destructor/weak/FFI complexity |
| Tracing GC | Easier cyclic/shared graphs; resources still need scoped cleanup | Collection CPU/heap/latency tradeoffs; thread barriers and roots need design | Significant runtime/FFI/embedded burden even with simpler user lifetimes |
| Explicit allocation / RAII | Precise resource control; safety depends on rules rather than convention alone | Allocator choice and deterministic scope cleanup; programmer burden | High misuse risk without static discipline, explicit foreign ownership |
| Hybrid | Potential progressive control | Conversion, escape, cycles and sharing costs may erase gains | Highest combined complexity unless boundaries are very small and precise |

Recommendation: do not adopt a universal hybrid yet. Compare owned value types plus scoped resources, arena-backed temporary graphs, and an automatic shared-graph alternative on three common tasks: a request pipeline, cyclic UI subscriptions, and a mutable graph algorithm. Measure allocations, peak memory, latency distribution, compiler/annotation complexity and error clarity. Include escaping callbacks, destruction failure and foreign calls. Use identical behavior and publish rejected cases. No such memory experiment has been executed in this milestone; copied scalar/Text values deliberately avoid making the choice accidentally.

## High-impact design alternatives

| Decision | Alternatives / tradeoff | Provisional recommendation, effort and reversibility |
| --- | --- | --- |
| Type foundation | Static inference: early errors/optimization but checker complexity; gradual: dynamic boundaries and checks; dynamic: simple initial authoring but weaker guarantees | Test a statically checked core with explicit dynamic/FFI boundaries later. High effort once generics/modules arrive; low reversal cost now. Permanent choice requires owner approval |
| Error model | Result/ADT: visible flow and matching; exceptions: concise nonlocal flow and unwinding; typed effects: composition and handler complexity | Compare resource cleanup and async propagation first. High maintenance impact; no permanent choice |
| Effects and capabilities | Inferred effects, explicit capability values, or runtime policy; each answers a different question | Start with an IO capability experiment and transitive effect query after modules. Medium prototype/high soundness effort; proposal only |
| Semantic authority | Source-derived graph; transactional structured source; graph-authoritative source generation | Keep source as ground state per confirmed requirements. Exact representation/schema not permanently frozen; persistent graph truth would demand reproducible source and synchronization proofs |
| Native backend | LLVM ecosystem/optimization; Cranelift generation tradeoffs; MLIR structured lowering; custom backend maximum maintenance | Keep interpreter now, compare two target adapters on one typed IR later. Integration medium–high; custom backend very high; no backend commitment |
| Frontend model | Library composition, typed UI surface, framework adapter, custom renderer | Browser-standard experiment comparing first two; high lifecycle/rendering maintenance, reversible while isolated |
| Compiler host | Rust: safety and typed invariants; TS/Python: faster iteration with host runtime; C++: mature native infrastructure and greater safety burden | Rust is installed and compiles offline here. Accepted only for initial implementation; moderate host-language learning/build cost, no effect on language identity |

Owner approval is needed before turning production memory, fundamental typing/errors/effects/resources, semantic authority, frontend model, or long-term backend into difficult-to-reverse commitments. No such commitment is made by these isolated experiments.

## Focused recoverable-error study for 0.7

Reviewed 2026-10-12. Rust's [recoverable error chapter](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html) uses Result values to distinguish successful results from errors and describes explicit matching and propagation. Its [match chapter](https://doc.rust-lang.org/book/ch06-02-match.html) requires exhaustive enum coverage. These are established mechanisms, not ORIGIN inventions.

OCaml's [error handling guide](https://ocaml.org/docs/error-handling) compares exceptions with option/result values and explains cleanup through Fun.protect when exceptions interrupt ordinary control flow. Its result approach makes failure a distinct return case; exception cleanup remains a separate concern. This supports studying data representation, propagation and cleanup independently rather than treating them as one incidental convenience feature.

ORIGIN engineering judgment: an isolated nominal sum-type and exhaustive-match experiment can test visible failure handling within the current copied-value/block model. Exceptions would require unwinding/cleanup rules; typed effects require handler/resource composition. Permanent selection remains open. The implemented enum experiment supports ordinary user-defined error values, without choosing generic Result, must-handle values, exceptions, effects, automatic propagation or resource cleanup. The number parser/batch program and 731 host-oracle cases provide finite correctness evidence, not ergonomics/performance or production-foundation evidence. Compare these alternatives on practical IO and cleanup/cancellation tasks next; see [ADR 0007](DECISIONS/0007-exhaustive-variants.md).

## Next research and measurement

For semantic edits, create a task corpus with semantic identity, name capture, stale requests, broken input, module changes and declared invariants. Compare plain text edits, a current mature language-server rename, and ORIGIN's bounded operations. Measure accepted-invalid edits, valid rejection rate, task completion, validation latency, patch size and review effort. Use several AI providers only as clients to the same protocol; keep model/version/prompts and human outcomes explicit. No AI productivity study has been run.

For performance, separate cold startup, warm execution, compilation, output size, peak memory, allocation counts, and latency percentiles. Publish hardware/OS/compiler flags/workload correctness checks, warm-up, repetitions and variability. An interpreted ORIGIN versus optimized Rust benchmark would measure implementation stage, not language potential. Avoid premature rankings.

Focused study above does not imply that every requested ecosystem has been studied deeply. C/C++ ABI and RAII details, Python scripting ergonomics, JavaScript interop, OCaml/Haskell inference/ADTs, Elixir supervision, Dart UI/runtime, Mojo numerical semantics, Roc platform/effect ideas, and Move resource types remain a prioritized literature backlog. LLVM lowering details, region calculi, capability security formalizations and full structured concurrency literature require deeper work before corresponding commitments. Extend this record with primary evidence when those decisions become active.

## Focused editor interoperability study for 0.8

Reviewed 2026-10-12: the published [LSP 3.17 specification](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md) defines byte-counted stdio framing and JSON-RPC lifecycle. Its [position specification](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/position.md) distinguishes negotiated code-unit encodings from compiler UTF-8 byte spans. [Ordered document changes](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/textDocument/didChange.md) operate against successive text states; [WorkspaceEdit](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/workspaceEdit.md) distinguishes version-capable clients from plain edits. These established mechanisms support adapting the existing checked graph rather than inventing separate name-resolution logic.

ORIGIN judgment: retain exact-source custom previews and use LSP as an interoperability adapter. Sequential rebuilds provide simple coherent semantics while persistent/incremental identity remains unresolved. A client-owned WorkspaceEdit is not evidence of disk atomicity or behavior preservation. Real process/overlay/encoding tests and an independent copied-project client now exist; editor usability, rebuild latency and the mature-language comparison remain unmeasured. See [ADR 0008](DECISIONS/0008-editor-adapter.md).

## Focused host IO experiment (package 0.9)

The real-file batch task now tests read/create authority, recoverable host errors, exclusive creation and partial-effect reporting with ordinary nominal enum results. [ADR 0009](DECISIONS/0009-host-io.md) compares whole-execution grants, passed capabilities, directory handles, streaming resources and complete-content publication. [IO.md](IO.md) records implemented behavior and evidence limits.

Rust's [exclusive-create documentation](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html) supports preserving an existing final entry; it does not guarantee full-write atomicity. [File synchronization](https://doc.rust-lang.org/std/fs/struct.File.html) and [OS error classification](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) require explicit partial-state and platform distinctions. [Windows naming rules](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file) motivate the portable data-path subset. A [cap-std directory handle](https://docs.rs/cap-std/latest/cap_std/fs/struct.Dir.html) is an alternative to the current race-prone canonicalize/open approach, not a validated dependency choice.

Next compare narrower passed authority and resource cleanup on this same task, including replacement races, interruption/cancellation, sync failure and larger streaming inputs. The present synchronous host-root policy provides useful bounded evidence without deciding permanent capabilities/effects/resources. Windows verification does not establish Unix portability or hostile-code isolation.

## Focused closed-host effect analysis (2026-10-13)

Koka's [effect typing](https://koka-lang.github.io/koka/doc/book.html) includes effects in function types and supports polymorphism across a broader behavior universe. ORIGIN's new query is deliberately smaller: finite static host-operation sets derived from existing resolved calls, with no type annotations, handlers or enforcement. This is an experiment toward useful machine inspection, not an equivalent effect system or originality claim.

The [Cornell data-flow lesson](https://www.cs.cornell.edu/courses/cs6120/2020fa/lesson/4/) describes iterative worklists and monotone fixed-point analysis. ORIGIN applies that established method to backward host-effect propagation over function calls. The current finite three-bit domain handles cycles; source/graph oracle tests and real CLI/LSP clients provide implementation evidence, not general effect soundness or performance proof.

[ADR 0010](DECISIONS/0010-host-effect-query.md) records alternatives. Next compare effect constraints, propagation ergonomics and narrower authority/resource handling on the real file task. Higher-order/dynamic calls, generic effect polymorphism, cleanup and contracts require separate design and evidence before permanent commitments.

## Parametric type-kernel study (2026-10-13)

The [Rust generic-parameter reference](https://doc.rust-lang.org/reference/items/generics.html) documents declaration-scoped parameters, and [abstract type parameters](https://doc.rust-lang.org/reference/types/parameters.html) separate generic reasoning from any one concrete use. ORIGIN's isolated model tests owner-sensitive rigid parameters and fresh inference variables, without adopting Rust's syntax, trait model, memory rules or code-generation choices.

[ADR 0011](DECISIONS/0011-parametric-type-kernel.md) compares direct template checking, instantiation, erasure and specialization. The kernel's independent finite assignment corpus, nested substitution cases, alias chain and concrete-pipeline bridge yield actual evidence. Its scope deliberately excludes source syntax and semantic protocols; integrating generic Result still requires declaration scopes, contextual constructors/patterns, recursive graph properties, error provenance, DTO/rename/LSP changes and runtime identity tests. Kernel tests are not a general inference soundness or performance proof.
