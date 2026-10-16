# Open architectural questions

No answer below is permanent. The prototype uses reversible local rules documented in LANGUAGE_SPEC and the experiment ADR. Approval is required before a major difficult-to-reverse language commitment, not before an already authorized isolated experiment.

| Question from founding §23 | Current position | Evidence / owner decision needed |
| --- | --- | --- |
| 1. Smallest coherent core? | Nominal records/enums, exhaustive match, typed value Lists, scalar control flow, functions and file modules are experiments; data/resource/error foundations remain open | Can the same rules express script data, resources and components without special cases? |
| 2. Fully static, gradual, other? | Scalar/List/generic nominal data/named functions now; no approved fundamental type model | Compare ADT/generic inference and explicit dynamic boundary; owner approves model |
| 3. Memory management? | Undecided; host Rust values are not the answer | Owned/region/ARC/GC task comparison, cycles and latency; owner gate |
| 4. Errors? | User errors and canonical Result/? now; primitive traps still terminate | Result/exception/effect cleanup and propagation comparison; owner gate |
| 5. Ownership/resources? | Undecided | Escape, destruction, async cancellation, foreign handles; owner gate |
| 6. Concurrency? | Structured lifetime direction; no task semantics | Cancellation propagation, joins, scheduling, shared state; owner gate |
| 7. Effects/capabilities? | Closed conservative host query now; distinguish type-level effects, passed authority and deployment policy | IO/FFI effect completeness and policy separation; owner gate |
| 8. Source/semantics consistency? | Exact source-derived immutable snapshot required | Incremental invalidation, partial programs, dependencies, target options |
| 9. Validated transformations? | Strict file/project snapshot rename previews and checked disk apply/inspected recovery | Broader transformations, semantic invariant contracts, collaborative buffers and stronger durability remain |
| 10. Contracts/invariants? | No syntax or verifier selected | Small checkable contract and explicit unsupported obligations |
| 11. Static versus runtime guarantees? | Static scalar/List/record/enum typing and exhaustive variant coverage; checked runtime arithmetic/limits | Define resource/interop contracts and avoid hidden unchecked escapes |
| 12. UI integration without core bloat? | Ordinary typed roles, checked static descriptors and finalized inventory/browser evidence; current ordinary-source two-pane composition | Broader lifecycle/accessibility/motion, sustained comparisons and permanent syntax/model owner decision |
| 13. Multiple execution targets? | AST/reference/direct IR and compiled Rust native; finalized 0.30 shared full-IR Wasm corpus/gate and actual browser audit passed | Broader application/embedding and ABI/cancellation evidence; LLVM/Cranelift/JS/WASI comparison; permanent backend owner gate |
| 14. Existing libraries? | Sealed source stdlib, tool JSON and provisional bounded Wasm/JavaScript data embedding | Broader useful browser/C bindings, ownership/error mapping and stable interop policy |
| 15. Why would developers adopt it? | Potential safer machine changes plus progressive control | Real-user task pilot and incremental integration, not feature survey alone |
| 16. Strongest counterargument? | Existing language servers could provide most tooling value | Build comparable existing-language baseline before novelty claim |
| 17. Clearest measurable advantage? | Not established | Fewer accepted-invalid edits and lower review cost at comparable task completion |
| 18. Feasible versus original research? | Lexer/checker/interpreter/rename feasible; broad resource/UI/contract synthesis unproven | Stage gates with falsifiable hypotheses and explicit failure criteria |

Further decisions: Unicode identifiers/normalization; permanent formatting policy, width wrapping and incremental/error CST representation (bounded recovery/formatting implemented); symbol identity through move/split/merge; module visibility and initialization; mutation/aliasing; generic specialization limits; exact integer families; public semantic wire stability; deterministic build semantics; portable debug mapping; license/release/support policy. Current single-file limitations must not become accidental permanent rules.

The verified 0.30 six-export mailbox and `origin.wasm-host/1` remain reversible embedding contracts, separate from native Rust bridge ABI 2 and any permanent foreign ABI. All integer observations use canonical decimal strings in distinct Wasm source/result schemas with explicit source lineage. Its full 48-stage gate, 70 profile observations/26 negatives and independent 78-attempt browser audit establish the archived experiment's bounded evidence. Separate actual keyboard Run/Cancel, checkpoint/fresh-volume/literal-markup/raw-preview checks and controlled stale-callback tests retain distinct scopes. These passes do not resolve permanent backend choice, sustained target performance, general host callbacks, resource transfer/cancellation or total allocation guarantees. Hard trap/OOM/clock/import failure or termination may prevent a final observation; memory-only virtual finish does not imply disk persistence.

The [component bridge](COMPONENT_GUEST.md) provisionally uses ordinary init/update/view, canonical Result, consistent nominal models and fresh data-only calls. Compiled static descriptors bind authority. Finalized 0.31 passed 51 stages, four builds/41 cases in both profiles and actual inventory/browser/focus audits. Its local JavaScript/Svelte comparison retained 44 Native joins with two warmups/nine measured repetitions and explicit Worker/HTTP costs. These scoped observations do not establish paint/INP, controlled caches or universal performance superiority.

Actual toolbar/Cancel focus loss on intermediate source was repaired and verified separately in finalized 0.31. Current [0.32 composition](COMPONENT_COMPOSITION.md) explores ordinary shared State/events/Views, bounded semantic trees and atomic two-pane restoration with fresh source-bound evidence. Persistent versus fresh instances, batching, state ownership, effects, lifecycle and rendering remain comparative decisions. No framework or UI syntax is permanent; all twenty work packages and the full frontend remain required.

## Historical milestones and decision boundaries

The versioned accounts below preserve their introduction-stage questions. Later source integration and current behavior are reflected in the table above, [CAPABILITIES.md](CAPABILITIES.md) and [PROGRESS.md](PROGRESS.md).

Nominal identity, exact named construction and copied record values are experimental in 0.6; structural typing, permanent algebraic-data rules, defaults, methods, permanent generic foundations/specialization and production ownership/layout remain undecided. Source generics are implemented experimentally in 0.11. Finite recursive type IDs and bounded runtime values do not settle those choices.

The 0.7 enum/match experiment permits ordinary recoverable user failures. Generic containers are implemented in 0.11 and canonical Result/? in 0.12. General must-handle obligations, exception capture/unwinding, cleanup, effects and async cancellation remain separate open decisions. Exact flat variant patterns are not a complete pattern-matching design.

The 0.9 host IO experiment supplies whole-execution read/create grants and ordinary nominal result/error values, with no escaping handles. It tests a real file task but leaves passed capabilities, general effect types, cleanup/cancellation, streaming, race-resistant directory access and durable publication unresolved. Compare those alternatives on the same task before a permanent resource/authority decision; see [ADR 0009](DECISIONS/0009-host-io.md).

The 0.10 three-tag host-effect query now propagates through checked helper calls and cycles, with exact snapshots and conservative branches. It is advisory, excludes traps/divergence/local state and makes no purity or totality claim. Effect polymorphism/annotations/handlers, contracts and narrowed runtime capabilities remain undecided; see [ADR 0010](DECISIONS/0010-host-effect-query.md).

An isolated [parametric type kernel](../experiments/generics/README.md) now tests rigid parameters, fresh call instantiation, nominal argument invariance, ambiguity, occurs checks and transactional failures. It does not decide the permanent type model or add source-level generics. Core integration must still handle source scopes, generic body obligations, recursive instantiated graph properties, specialization limits, semantic IDs/edits and runtime representation. See [ADR 0011](DECISIONS/0011-parametric-type-kernel.md).

The 0.12 canonical Result experiment selects exact error identity and a fixed read-only library protocol as a reversible baseline, with source-owned operator contracts and explicit bare-expression acknowledgement. User-declared propagation roles, generalized conversion/bounds, complete consumption obligations and resource destruction remain alternatives requiring evidence/owner decisions. See [ADR 0013](DECISIONS/0013-result-propagation.md).

The 0.13 passed-authority and 0.14 native-directory experiments now provide a concrete baseline. Opaque copy delegation, entry-only acquisition, explicit-mode ambient denial, bounded revocation and host release are implemented; general ownership/lexical cleanup/cancellation and effect types remain open. Source generics have been integrated since 0.11; the isolated-kernel paragraph above records its original research stage. See [AUTHORITY.md](AUTHORITY.md) and [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md).

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.

The 0.17 experiment selects explicit named function references for a reversible first callback package. It does not decide capturing closure environment ownership, recursive callable aliases, rank-N polymorphism, subtype/effect variance, native representation or general borrowed callback lifetimes. Alternatives and evidence are in [ADR 0018](DECISIONS/0018-function-values.md).

Package 0.18: The 0.18 experiment chooses explicit immutable snapshots for the first anonymous closure form. It does not decide borrowed/mutable environments, native layout/allocation, general recursive/shared state, effect variance, rank-N values or async capture lifetimes. Alternatives are recorded in ADR 0019. See [CLOSURES.md](CLOSURES.md).

Package 0.19: Native interpreter list loops are an implementation choice behind existing source signatures, not a native ABI or final allocation/cost model. General typed IR optimization, builders/iterators, callback effect precision and cross-target performance decisions retain their original scope. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).
