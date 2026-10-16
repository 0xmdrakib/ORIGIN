# ADR 0012: source-owned generic data and named functions

Status: reversible implementation in package 0.11, following [ADR 0011](0011-parametric-type-kernel.md). No permanent type/memory/error/backend decision is approved by this record.

## Problem and resulting behavior

Concrete success/error containers duplicate payload shapes and functions. ORIGIN now accepts parameterized records/enums/functions, checks generic bodies rigidly and instantiates calls and constructors from explicit arguments or local context. `Result<Int, Text>` supplies the missing error parameter to `Result::Ok(value: 42)`. Without that context the compiler reports ambiguity, preserving exact type identity and avoiding hidden defaults.

## Alternatives and experiment

| Alternative | Benefits | Costs and current choice |
| --- | --- | --- |
| Concrete declarations only | Established implementation | Repetition; retained compatibility baseline |
| Expand concrete source before checking | Simple examples and eventual specialization | Invalid universal bodies may escape until instantiated; source provenance and exponential growth obligations |
| Rigid bodies plus bounded fresh inference | Reusable universally checked code and source-owned symbols | More contextual inference/diagnostics; chosen reversible frontend experiment |
| Global inference and traits immediately | More expressive abstraction | Constraint/coherence complexity; separate future experiment |
| Erased development interpreter | Reuses checked functions, no code specialization explosion | No native representation/performance evidence; chosen temporary execution strategy |
| Native monomorphization/shared dictionaries | Potential specialization or sharing tradeoffs | Requires typed IR, layout and comparable benchmarks; no permanent choice |

The bounded verified type-term kernel now serves a source adapter derived from the complete checked module graph. Parameter declarations retain exact source scopes and are navigable/editable. Data arguments remain invariant. Recursive printability uses symbolic parameter requirements rather than expanding instantiated fields. Decode/substitution count expanded nodes; deep application checking returns diagnostics instead of exhausting the Windows test stack. Unary and left binary chains use iterative checking.

## Validation and limits

See [GENERICS.md](../GENERICS.md) for exact syntax, inference limits, wire revisions, interpreter erasure and reproducible evidence. The real two-module example exercises generic Option/Result/Box and fallback functions. Independent CLI and framed-LSP clients rename a source-owned type parameter in copied projects and compare output. Negative/oracle regressions include wrong/ambiguous arguments, rigid-body failures, phantom identity, scopes, aliases/cycles, growing types, recursive graph properties and compiler stack limits.

No closure types, traits, higher-kinded parameters, subtyping, user-defined constraints, built-in Result/Option prelude, propagation operator or cleanup is introduced. Existing concrete IO result declarations remain compatible. Static host-effect queries remain declaration-based and conservative. No benchmark or proof is inferred from the test counts.

## Reversibility and next experiment

Source and wire changes are explicit compatibility boundaries. The kernel is not a competing semantic authority; AST/checker state supplies its headers/templates. Replacing inference or future runtime lowering must preserve the negative/oracle corpus, exact-source references, validated edits and declared invariant semantics. Compare explicit error propagation on the file-processing task next; retain the original broader goals and approval requirements for permanent foundational choices.
