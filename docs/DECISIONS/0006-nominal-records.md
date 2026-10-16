# ADR 0006: reversible nominal record experiment

Date: 2026-10-12. Status: implemented experiment in 0.6; not a permanent language-foundation decision.

## Problem and alternatives

Scalar/List-only programs cannot directly name domain data such as products and warehouses. Parallel Lists hide relationships and give tooling no declaration-owned field identity. We need an executable data model that can test signatures, mutation, module identity and compiler-validated edits together.

Structural records would accept equal field shapes across independent definitions and could reduce conversion ceremony, but require deliberate compatibility, field identity and rename rules. Nominal declarations distinguish domain types and provide an explicit owner for fields; the tradeoff is reduced implicit interchangeability. Tuples avoid field-name machinery but do not support the domain/edit experiment. A full algebraic/generic/ownership design would broaden the foundational commitment before these interactions have evidence.

## Experimental choice

Implement explicitly typed top-level nominal records with exact named construction, copied values, field/index projection paths, finite recursive type IDs and shared module signature resolution. No methods, defaults, inheritance, hidden conversions, layout or user generics are introduced. Records use the existing expression/flow/runtime pipeline and source-authoritative inspection/edit protocol. Compiler type/header resolution lives in `compiler/types.rs`; checked semantics, execution and rename remain separate responsibilities.

Type IDs name declarations in the exact snapshot. Shared aliases use the same ID. Cross-file interfaces are resolved before body checking, and recursive graphs are not expanded. Semantic descriptors retain field declaration order, independent of deterministic sorted runtime rendering. Rename validation must map nominal IDs before comparing types/signatures and record membership, rather than reject harmless offset/display-name changes or accept a wrong binding with the same shape.

Copied values preserve the existing List experiment and avoid introducing shared mutable aliases as an incidental feature. The interpreter may borrow read-only storage internally. Records and Lists require a joint value-depth bound because recursive records permit arbitrarily deep values even when the source type syntax is shallow. Every construction/update checks depth and weight; ancestor updates are preflighted before mutation. Limits and logical work are development heuristics, not production memory guarantees.

## Evidence, cost and reversibility

The executable three-file inventory example parses data, updates a copy and computes totals. Tests exercise independent generated inventories, nominal type mismatches, self/cyclic imports, source-order effects, metadata, field/type rename and recursive growth. Debug/release/compiler checks and their actual outcomes are recorded in [PROGRESS](../PROGRESS.md); no native performance claim follows from a Rust interpreter build.

The cost is compiler/runtime/schema surface and repeated copy work. Printing/comparison checks traverse reachable type graphs, and runtime record lookup remains a development implementation. Copying is convenient for small examples but has not been justified for large production values. Field rename changes debug-rendered labels, so binding preservation is not a proof of all observable-output equivalence. No release promises stable ABI or serialized record data.

Syntax/schema revisions are explicit; the experiment can change without migrating a public ecosystem. Choosing structural versus nominal types permanently, ownership/resources, error/effect semantics or representation/ABI still requires alternatives, evidence and owner approval under founding section 26. This reversible implementation uses the founding authorization to explore, without making those commitments.

## Next evidence

Use records with recoverable failures and practical IO, measure realistic copy/query/update workloads, investigate algebraic data and exhaustiveness, and expose type/field navigation to an editor. Preserve package/privacy, resource, performance, UI and interoperability requirements in the full acceptance gates.
