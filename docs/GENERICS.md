# Generic data and named functions in ORIGIN 0.11

Status: implemented reversible source/compiler/tooling experiment, introduced in 0.11. Current 0.12 error/protocol additions are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). This does not adopt a permanent polymorphism, representation or specialization strategy. [ADR 0012](DECISIONS/0012-source-generics.md) records alternatives and boundaries.

## Source forms

```origin
record Box<T> { value: T }
enum Result<T, E> { Ok { value: T }, Err { error: E } }
fn identity<T>(value: T) -> T { return value; }

let boxed = Box(value: identity(42));
let result: Result<Int, Text> = Result::Ok(value: boxed.value);
let explicit = Result::<Int, Text>::Err(error: "invalid input");
print(identity::<List<Int>>([]));
```

Declarations accept 1–32 type parameter names. They are scoped to that declaration: record fields, all enum payloads, or a function signature and body. Duplicate parameters and names shadowing primitive types, intrinsics, imports or module declarations are rejected. A value binding cannot shadow a current type parameter. Separate declarations may use the same parameter spelling without sharing identity.

Types use `Box<Int>` and `alias.Result<Int, Text>`. Explicit expression arguments use `Box::<Int>(value: 1)`, `identity::<Int>(1)` and `alias.Result::<Int, Text>::Ok(value: 1)`. The `::<` marker prevents confusion with relational `<`. Type lists and parameter lists require nonempty, exact arity and do not accept trailing commas. Existing constructor payload trailing commas remain supported. Type arguments cannot be applied to primitives, parameters or closed intrinsics.

## Checking and inference

Functions are checked once with rigid, declaration-owned parameters, including unused functions. `fn bad<T>(x: T) -> T { return 1; }` fails. Operators/printing cannot assume an unconstrained parameter is Int, printable or comparable. Structural operations known from a signature, such as indexing `List<T>`, reading `Box<T>.value`, constructing a corresponding value and forwarding T to another generic function, work universally. Trait/interface bounds, overloads and higher-order polymorphism are separate work.

Each call/constructor gets fresh inference variables. Constraints come from explicit resolved arguments, the expected result/nominal instance, and available argument/payload hints. Hints never validate source: after solving, every argument, payload, branch and arm is checked against the instantiated signature. No Any, default error type or implicit conversion fills unresolved variables. `Result::Ok(value: 1)` needs its E supplied by context or `::<Int, Text>`. Conflicting constraints fail atomically; inference variables are never published in semantic output.

Inference is local and contextual, not a complete global solver. Hints inspect at most 64 recursive expression levels and 32 nested applications; introduce an annotation, explicit arguments or intermediate binding when context cannot be found. Type annotations, function arguments/returns, list elements and copied field updates propagate concrete or outer-rigid types. Pattern syntax remains `Result::Ok { value: item }`; the checked scrutinee supplies the instance arguments, and coverage remains exact and exhaustive.

`Box<Int>` differs from `Box<Text>` even when a parameter is unused. Arguments are invariant, and equal field shapes do not make different declarations interchangeable. Aliases of the same module retain identity. Recursive declarations reference finite nominal IDs; their fields are not textually expanded. Printability/comparability use a finite fixed point of required parameter indices and forbidden Unit fields, so growing definitions such as `Grow<T> { next: List<Grow<List<T>>> }` do not cause infinite graph expansion. Phantom parameters do not require printing an absent payload.

## Resource limits and interpreter

Type nesting is limited to 32. Kernel inference has at most 65,536 work steps per attempt and a cumulative 1,000,000-step project catalog budget, including rejected hints and expanded result nodes. Expanded type decoding and substitution each stop after 4,096 nodes rather than blindly cloning exponential instances. E0240 reports arity, E0241 scope/reserved names, E0242 ambiguity and E0243 depth/work exhaustion. Static application checking limits nested calls/record/variant constructors to 32 (E0244); sequential intermediate bindings avoid this stack bound. Unary and left-associated binary chains are checked iteratively while retaining per-expression types. Existing parser depth 128 and runtime depth 96 are separate bounds.

The development interpreter erases type arguments and reuses each function body. It still stores nominal declaration names on record/enum values. Static checking prevents differing instances from crossing typed boundaries; no dynamic casts/reflection or foreign bypass exists in this subset. This is neither monomorphized machine code nor a choice of future native layout. Existing checked arithmetic, fuel, copy isolation, IO authority, value depth/weight/work and output bounds still apply. These bounds are not a process sandbox or a global memory/time quota.

## Semantic and editor contracts

The 0.11 introduction used syntax `origin.syntax/0.8`; standalone semantic/inspection and rename families are 0.9; project families are 0.6; recovery is 0.4. Diagnostics/execution remain 0.8, format 0.3 and effects 0.1 because those envelope shapes do not change. Old rename revisions are explicitly rejected.

Generic declarations add nonempty `type_parameters`; calls/constructors add nonempty `type_arguments`; unresolved Named and checked Record/Enum types add nonempty `arguments`. Empty arrays are omitted for ordinary declarations. A checked rigid parameter serializes as `{"Parameter":{"id":SOURCE_ID,"owner":DECLARATION_ID,"index":0,"name":"T"}}`. Source parameter symbols use kind `type_parameter`, declaration scopes/spans and normal type references; their IDs follow the same snapshot rules as other symbols. Fully instantiated expressions publish argument-bearing types; generic bodies may publish rigid types owned by their declaration. No solver/session IDs escape.

Definition, references, generic hover, document symbols and compiler-validated rename work in the stdio server, including Unicode unsaved overlays. Rename rechecks type argument order, mapped parameter/nominal identities, signatures, descriptors and reference binding. Host-effect queries count declaration calls without creating duplicate nodes for each type instantiation; conservative host-effect meaning is unchanged.

## Reproduce

```powershell
cargo test --offline --locked --test generics --test generic_terms
cargo run --offline --locked -- project-run examples/generics/main.origin
python -X utf8 tools/generics_demo.py
python -X utf8 tools/verify.py
```

The independent CLI/framed-LSP client checks generic Option/Result/functions, exact metadata, checked type-parameter edits and equal output from separate renamed copies. Generated source programs compare scalar/list values against Python/Rust host expectations. Kernel oracle tests retain independent constraint search and failure/occurs/rollback coverage. Growth, nested applications, depth, recursive printability, rigid-body rejection, aliases/cycles, formatting/recovery, staleness and effect interactions have targeted regressions. Passing evidence is recorded in `artifacts/verification/latest.json`; finite tests do not prove general soundness or performance superiority.

Package 0.12 adds compiler-owned `std:result`, postfix propagation, bare-result acknowledgement and typed operator tooling; current revisions and exact rules are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). Legacy IO enums and their authority/physical-effect semantics remain compatible.

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Unrestricted source generic arguments include copied data/opaque authority types. Resource leaves and resource-carrying acquisition envelopes are excluded in 0.15 (E0273, or E0271 in container annotations); direct non-generic parameters borrow resources. The term kernel models finite nominal identity, while the source admission layer enforces these lifetime restrictions. Generic borrow constraints remain a separate extension.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.

Package 0.17 adds structural Function terms to the same bounded transactional kernel. Signature inputs/results are invariant, substituted recursively and included in occurs/depth/work checks. References instantiate generic source functions from explicit arguments or expected Fn context; stored values are monomorphic. Higher-order calls may require explicit reference arguments/result context. See [FUNCTION_VALUES.md](FUNCTION_VALUES.md).

Package 0.18: Closures resolve annotated signatures/capture types in the enclosing rigid parameter environment. Generic factories instantiate environments per call without generic closure declarations or inferred Any. Checked T rename maps anonymous signatures and capture descriptors. See [CLOSURES.md](CLOSURES.md).

Package 0.19: Private native list contracts independently describe callable inputs/results using rigid public wrapper types. Return rules select an actual Fn result, with no Any/default type or relaxed resource argument rule. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).

Package 0.20 also bounds compound source signatures and retained semantic type bytes; see [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md) for host limits and reporting.
