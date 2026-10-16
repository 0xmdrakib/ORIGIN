# ADR 0011: isolated parametric type-kernel study

Historical status at package 0.10: research implementation and finite tests; **not a source-language feature or permanent type decision**. Package 0.10 and existing wire contracts remain unchanged.

## Problem

Concrete enums duplicate success/error containers for each payload type. Generic Result and reusable data/functions need parameter scope, substitution, inference, nominal identity and source/tooling integration. Ad hoc textual replacement or treating type parameters as unconstrained concrete placeholders would permit capture and invalid universal bodies.

The [Rust Reference](https://doc.rust-lang.org/reference/items/generics.html) documents declaration-scoped generic parameters, while its [type-parameter reference](https://doc.rust-lang.org/reference/types/parameters.html) describes their abstract role. These are prior-art scope considerations, not a choice to adopt Rust's full type system or syntax.

## Experiment and alternatives

Implement shared immutable type terms, rigid owner-sensitive parameters, session-local inference variables, capture-free instantiation, invariant nominal unification, occurs checks and transactional constraint groups under cumulative work/depth bounds. Validate this kernel independently and against concrete specializations accepted by the current ORIGIN compiler before changing source/semantic protocols.

| Approach | Benefit | Cost / decision status |
| --- | --- | --- |
| More concrete result enums | Works with current compiler | Repetition remains; baseline only |
| Text substitution | Quick apparent generic examples | Loses binding/source identity and fails capture/recursive-type reasoning; rejected for the kernel |
| Rigid template checking plus fresh call inference | Separates universal body validity from instantiation | Needs source scopes, obligations and complete instantiated graph handling; current model experiment |
| Monomorphize source/IR before checking | Concrete operations and possible native specialization | May accept invalid generic bodies until used; needs growth limits and original-source mapping; not chosen as permanent checking strategy |
| Erase runtime type arguments after static checking | Can reuse the existing development interpreter | Must preserve static instance identity and later layout/trait decisions; research alternative, not implemented generics |
| Full polymorphic/trait system immediately | Broader abstraction | Larger inference, coherence, specialization and diagnostic obligations before the simpler model is validated; retained future work |

The kernel never edits source and is not a second executable semantic authority. Its declaration IDs and templates are test inputs. A future integration must derive them from actual parser/checker state and retain exact source references. Compiler-owned shared terms make no commitment about language value ownership or collection.

## Evidence and limits

[The experiment](../../experiments/generics/README.md) documents 17 named tests, 80 nested type cases, 256 independently searched constraint sets, a 900-variable alias chain and 64 executed concrete enum specializations. Failed constraints leave no new committed bindings and consume work; unresolved or infinitely recursive inference is rejected. Full gate results are in [PROGRESS.md](../PROGRESS.md).

This is not a soundness proof, source-level generic support, benchmark or production type foundation. Recursive nominal references stay finite in terms, but expanded generic field graphs and growing specialization still require explicit limits. Lexical source scopes, generic source recovery, contextual syntax, declaration/body checking, patterns, printability, modules, rename, DTOs and editor support remain integration work. No feature release is claimed merely because kernel tests pass.

## Next work and reversibility

Integrate parameterized records/enums and function signatures with source-owned parameter declarations, explicit/contextual instantiation and checked patterns; preserve exact-source navigation/rename and conservative host-effect queries. Compare interpreter erasure and specialization on the same generic Result/file task. Only then consider propagation syntax and richer bounds. Owner review is required before permanent fundamental type/error/resource choices.

The experiment is loaded only by its integration test module. Removing or replacing it leaves current ORIGIN source behavior and protocols unchanged. Its scenarios remain useful regression requirements for the eventual integrated implementation.

## Follow-up in 0.11

[ADR 0012](0012-source-generics.md) promotes this kernel into the real compiler with source-owned generic declarations, contextual inference, rigid body checking, semantic/editor integration and independent clients. Earlier statements in this record describe the isolated 0.10 research boundary. The oracle test scenarios remain in use through a reexport shim.
