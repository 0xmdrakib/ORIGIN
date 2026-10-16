# Risks and counterarguments

| Risk | Consequence | Mitigation / evidence gate |
| --- | --- | --- |
| A new language is unnecessary for semantic tooling | Years of ecosystem work for advantages an existing compiler could supply | Compare with mature LSP/compiler interfaces before claiming originality |
| Too many domains fragment the core | Unteachable or inconsistent collection of sublanguages | Minimal core plus explicit domain layers; test shared semantics on actual tasks |
| Hybrid resources become unmanageable | Unsound escapes, hidden copying, cycles, unpredictable destruction | Model comparisons before commitment; separate research implementations |
| Static information is mistaken for intent | Validated changes still violate user requirements | State validation scope; add explicit contracts/tests; retain human review |
| Stable identity is overpromised | Edits target the wrong element after source changes | Exact snapshots and snapshot-local IDs now; ambiguity-aware mappings later |
| File writes partially commit or race | Source/semantic divergence and lost work | Current pure previews; future project CAS/journaling/rollback and failure injection |
| Incomplete-source parsing is brittle | Poor IDE and AI repair workflows | Separate bounded recovery implemented; conservative synchronization/secondary errors remain; explicit error CST/incremental evidence needed |
| Native/browser semantics diverge | Different overflow, errors, order or resource behavior | Backend-neutral semantic corpus and explicit foreign boundaries |
| Native compilation is mistaken for performance | Misleading claims and poor product decisions | Correctness-matched workloads, transparent configs and separate metrics |
| UI lifecycle/reactivity leaks or races | Broken state, unnecessary work and inaccessible interaction | Disposal/cancellation tests, real browsers and human evaluation |
| Flexible authority weakens invariants | Development exceptions silently leak to production | Separate language invariants, capabilities, runtime policy and OS isolation |
| Prototype limits are mistaken for security | Host exhaustion or unsafe trust in generated code | Document no sandbox/global quota; bounded corpus is not exhaustive fuzzing |
| Missing libraries and interoperability | Developers cannot use it for practical work | Choose a useful integration before broad syntax growth; staged adoption |
| Public wire schema freezes internal structures | Tool consumers block compiler evolution | Version DTOs explicitly; separate internal/public models before stabilization |
| One-platform testing misses failures | Linker, newline or encoding regressions | Current Windows evidence only; add multi-platform CI when repository hosting is chosen |
| Dependencies/build supply chain | Reproducibility or compromise risk | Small pinned graph and lockfile; review updates and release policy later |

The interpreter's source/depth/step/text/output/list/value-work limits address some accidental runaway workloads. They do not bound every host allocation, constitute a formal safety proof, or protect against a compromised OS/dependency. The experimental std:io module permits explicitly granted file reads/new-file writes; network and unsafe primitives remain unavailable. The host CLI separately reads source/request files supplied on its command line. These boundaries must remain explicit as capabilities are added.

Do not turn deferrals into deleted goals. If an experiment disproves a proposed design, record the result, preserve the requirement, and present alternatives or an explicit owner-approved rejection. A failed hypothesis can still be useful research progress.

Typed Lists currently copy owned values; internal read borrowing prevents repeated ancestor clones but does not solve general allocation, aliasing or resource lifetimes. Closed intrinsics are not a complete standard library or generic/contract system. Unicode whitespace follows host tables and text indexing counts scalars, which is unsuitable as a grapheme cursor API. Primitive parse/assert failures still terminate; the 0.7 user-defined enum parser returns recoverable values. These restrictions must be tested on real tasks before production type/resource/error choices.

Recursive record types allow deep runtime values even with shallow type syntax. Construction and mixed field/index updates now enforce a joint 64-container depth bound and ancestor weight preflight; this is a bounded development defense, not a production memory model. Finite type IDs prevent recursive type expansion. Rename maps these snapshot IDs and field membership, but changing a field name changes its rendered label. Stable serialization/layout and behavioral preservation require separate guarantees.

Exhaustive match covers current closed enum variants and named payload fields; it does not prove callers handle every returned value or convert runtime traps into data. Adding a variant can invalidate matches in dependent modules. Variant/payload labels are visible in debug rendering and source edits can change runtime logical weights. Resource cleanup, foreign failures, must-handle values and async cancellation still require explicit design/evidence.

The 0.8 editor adapter has sequential synchronous rebuilding and bounded buffers. Incremental text synchronization does not imply incremental compilation, cancellation or measured large-workspace responsiveness. Lost/oversized buffer ownership disables semantic answers. LSP closed null-version edits and unversioned clients do not receive exact disk CAS guarantees. Reparse-point creation is denied in this managed Windows environment; the explicit junction integration regression remains ignored/unverified here, not counted as passed. See [EDITOR.md](EDITOR.md).

## Host IO experiment

Package 0.9's explicit roots separate data authority from project loading, but functions share whole-execution grants. Canonicalize/check/open remains vulnerable to replacement races, and blocking OS calls have no interpreter deadline. Partial writes or sync failures can leave new files; failures expose creation/byte state, and effects survive later traps. A bounded ledger can omit attempts after its limit, and filenames can reveal sensitive data. No cleanup, crash recovery, directory durability or sandbox claim follows. Unix symlink tests are prepared without local execution evidence. See [IO.md](IO.md) and [ADR 0009](DECISIONS/0009-host-io.md).

## Advisory static host effects

The 0.10 query includes every syntactic branch and may request grant kinds for operations that never execute. It also deliberately omits traps, divergence, allocation and local mutation, so an empty set cannot certify purity, totality or sandbox safety. Reports expose exact sources and snapshot-local identities, requiring ordinary source-access discipline and refresh after edits. Future dynamic calls/FFI/handlers must extend coverage rather than default to no effects. The analysis is synchronous with indirect source/graph bounds, not a wall-time or global memory guarantee. See [EFFECTS.md](EFFECTS.md).

The 0.14 scoped FS backend uses pinned cap-std directory handles with executed Windows retention/release tests. Legacy ambient IO retains canonical-path races; explicit mode is required to exclude that bypass. Library adoption expands the dependency trust surface and does not establish a process sandbox, a content snapshot, cross-platform race safety, general source cleanup or an advisory scan. See [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md).

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.

Package 0.18: Closure snapshots can duplicate logical data and trigger work/weight limits; eager copied-list helpers can be quadratic. Conservative callable unions can overstate effects and grants. Immutable environments avoid mutable capture cycles in this subset, while borrowed/mutable/native/asynchronous designs still require ownership/security and comparative performance evidence. Explicit source metadata and finite oracles do not prove the full language secure or fast. See [CLOSURES.md](CLOSURES.md).

Package 0.19: Logical value work does not measure physical copy/allocation bytes or CPU cycles. Native/source helper timing varies by host and workload; no timing threshold is an acceptance shortcut. Algorithm changes alter prototype budget thresholds. Incremental output/fuel/depth checks and resource cleanup remain mandatory, and source archives/hash records are reproduction evidence rather than a bit-identical build guarantee. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).

Package 0.20 adds reversible compiler/editor admission and metadata work controls, host-configurable aggregate limits and independent rejection/repair evidence; [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md) defines the bounds and their limits.

Package 0.21 adds a provisional structured typed execution IR query, checked generic instantiation seeds and a reference-only lowering roundtrip. [TYPED_IR.md](TYPED_IR.md) defines the supported scope, source/binding/type/resource evidence and the separate direct-evaluator/backend work.

Package 0.22 adds direct structured IR dispatch/indexed frames with explicit capacity admission, preserved source/control/resource behavior and differential/physical IO observations. [DIRECT_IR.md](DIRECT_IR.md) defines the provisional engine, shared-kernel evidence limits and subsequent target work.
