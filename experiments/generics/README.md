# Parametric type-kernel experiment

Status: the independently tested kernel has been promoted into `compiler/type_terms.rs` and integrated in ORIGIN 0.11. The local `type_terms.rs` now reexports that exact implementation for the original oracle tests. [GENERICS.md](../../docs/GENERICS.md) specifies real source/compiler/editor behavior; [ADR 0011](../../docs/DECISIONS/0011-parametric-type-kernel.md) retains the historical isolated experiment.

```powershell
cargo test --offline --locked --test generic_terms
```

## Question being tested

Can reusable type templates retain declaration identity, substitute parameters without capture, infer contextual arguments, reject ambiguous/infinite types and roll back failed constraint groups with bounded work?

The current compiler has concrete nominal records/enums and nested Lists. Generic Result needs parameterized payload signatures, contextual construction, instantiated pattern bindings, type references/renames and graph-property checks. Before those changes, this kernel separates the underlying inference operations from parser/runtime/snapshot integration. The source integration now uses these operations through a source-owned catalog and bounded adapter.

## Implemented model

`type_terms.rs` represents scalar, List, nominal application, rigid parameter and inference-variable terms. Immutable shared compiler terms avoid copying a whole subtree for each occurrence. This host representation does not select ORIGIN's runtime memory model.

* Nominal heads use a declaration ID and ordered argument list. Equal-shaped distinct declarations stay incompatible, and all arguments are invariant.
* Rigid parameters use owner ID plus position. Different owners are not interchangeable. Checking a universal body cannot turn a rigid parameter into Int merely because one caller uses Int.
* Each instantiation replaces only its owning parameters. Missing explicit arguments receive fresh variables; foreign rigid owners remain unchanged. Explicit arity and header kind are checked.
* Inference variables have a private session identity. Mixing variables from separate unifiers fails instead of accidentally capturing equal numeric indices.
* Constraints in one `unify` call commit all new bindings together. Mismatch, occurs-check failure and budget errors discard staged bindings. Failed work is still charged.
* Occurs checks reject direct and indirect equations such as `a = List<a>`. Nominal references to recursive declarations remain finite; field definitions are not expanded by this kernel.
* `normalize` resolves inference bindings while permitting rigid parameters for universal checking. Unbound variables report ambiguity. `ground` additionally rejects rigid parameters before concrete specialization.

The nominal header registry distinguishes records/enums from functions. It checks known heads, type-argument arity, parameter indices and the boundary between declaration templates and inference variables. It does not perform lexical source resolution; a future frontend must supply correctly scoped declaration identities. Owner/position IDs are internal model keys, not a public semantic ID scheme.

## Bounded operations

Default limits are type nesting 32 and 65,536 cumulative work units per inference session. Research callers may choose depth 1–128 and work 1–1,000,000. A work unit records a visited/dereferenced type-term step or fresh-variable allocation; it is not bytes, instructions or wall time. Failed attempts consume the same cumulative budget. IDs do not wrap silently.

Alias walking and validation are iterative. Temporary path compression belongs to one operation, so a failed transaction does not mutate committed bindings. Substitution/normalization use memoized shared terms and bounded structural recursion. Final validation checks expanded depth even when a cached subtree is reused at a deeper location. All used type roots must normalize successfully before a future compiler publishes checked types; intermediate bindings alone are not a completed type check.

These limits do not account for every host allocation, string byte or already-created input term. Inputs originate in a future bounded compiler frontend; this model is not a hostile-input sandbox. Nominal field-graph expansion, printability through generic recursion, specialization growth and generated-code size need separate bounds before integration.

## Actual evidence

The 17 named Rust tests cover contextual Result inference, unresolved error parameters, separate instantiations, rigid ownership, foreign sessions, capture-free substitution, invariant nominal identity, atomic failure, direct/indirect occurs checks, malformed headers/arity/templates, limits, cached expanded depth and finite recursive declaration references.

Generated cases include:

* 80 nested ground instances compared with independently constructed expected type trees.
* 256 constraint sets compared with exhaustive assignments in a separate scalar/List oracle. This corpus has three variables and at most one List per equation side. Every finite solution has a representative of depth at most four, so enumerating that domain is complete for this deliberately bounded corpus, not arbitrary generic inference.
* A 900-variable alias chain which fits the default work budget and normalizes without recursive alias traversal.
* 64 concretely specialized enum programs accepted and executed through the existing real ORIGIN pipeline, with expected sum output and host-effect inspection. These generated concrete programs do not validate generic source syntax or original-source mapping.

Formatting/Clippy and the full repository gate also cover the experiment. `tools/verify.py` now hashes `experiments/`, with a failure regression proving that mutation there prevents a pass. Actual debug/release results are recorded in [PROGRESS.md](../../docs/PROGRESS.md).

## Integration work still required

1. Add parameterized declaration/type/application syntax, precise spans, lossless recovery and formatting rules.
2. Bind source parameters to their own declaration symbols and map them to model owners/positions; retain source-derived semantic authority.
3. Collect generic headers across modules before resolving templates, then check declared bodies with rigid parameters and calls/constructors with fresh instantiations.
4. Carry complete instantiated types through constructors, patterns, field/index access, equality and printability. Bound recursive/growing nominal graphs.
5. Choose and test erased interpreter metadata versus specialization, including phantom parameters, generic recursion and later native lowering.
6. Extend inspection, rename validation, LSP, exact snapshots, schema revisions and compatibility rejection tests together.
7. Add a source-written generic Result/Option library, ordinary propagation examples and real-file integration without hiding partial-write or resource behavior.

Traits/bounds, variance, higher-rank/first-class polymorphism, const/lifetime parameters, propagation syntax, must-handle rules, exception cleanup and production resource semantics are not selected by this kernel. Permanent foundational commitments remain subject to founding section 26.
