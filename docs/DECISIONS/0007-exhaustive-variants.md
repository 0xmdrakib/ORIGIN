# ADR 0007: explicit variants and exhaustive match experiment

Date: 2026-10-12. Status: implemented reversible experiment in 0.7, not a permanent error/type/resource decision.

## Problem and alternatives

The record/List core can store domain data, but terminating parse/assert diagnostics prevent a program from recovering from ordinary invalid input. A Boolean-plus-payload record permits invalid combinations and does not force callers to distinguish success from failure when inspecting a result.

An explicit sum type separates mutually exclusive variants and can check case coverage. Exceptions would add nonlocal control flow and require unwinding/cleanup rules. Typed effects offer another direction but require handler/composition and resource interaction experiments. These are alternatives for a permanent error model, not an assertion that one is always better. Focused primary-source findings are recorded in [RESEARCH.md](../RESEARCH.md).

Flat global variant constructors would introduce collisions between independent enums. Reusing `Type.Variant(...)` conflicts with existing `alias.function(...)` parsing. This experiment uses `Type::Variant(...)` and `alias.Type::Variant(...)`, with declaration-owned variant/field identities and explicit named payloads matching the record construction model. Syntax remains experimental rather than a claim of originality.

## Choice and interaction rules

Add top-level nominal enums with named variant fields and a statement match requiring every variant exactly once. Pattern fields create immutable arm-local bindings or explicit `_` discards. Exact field sets and no guards/nested patterns keep the initial coverage rule precise; broader patterns remain future work. Match follows existing block lifetime, return, loop-exit, left-to-right evaluation and type checking rules. This is a shared language data/control feature, not a special error-only runtime.

Headers/signatures resolve finite recursive record/enum graphs before bodies. Semantic DTOs include enum/variant/field membership, type/constructor/pattern references and arm binding scopes. Rename maps type identities and variant/field order after edits; text movement must not be mistaken for a nominal type change. Formatter/recovery and wire revisions change explicitly with the new grammar.

Enums retain the copied-value experiment. They participate in the same graph printability, value-depth, weight, step and cumulative-work checks. Direct field access cannot bypass variant matching. Variant/payload labels are visible in debug rendering; rename checks do not prove general output equivalence. Empty enums, generic variants, layout and ABI are not specified by this experiment.

## Evidence and limits

The ORIGIN-written integer parser uses typed success/error values with Empty/Invalid/Overflow cases and checks boundaries before signed arithmetic. A batch program continues after bad inputs. Independent host parsing checks valid/invalid/minimum/maximum/overflow cases. Regression tests cover exhaustive return flow, fresh loop scopes, immutable binding/copy isolation, module aliases/recursion, metadata, rename, recursive value limits and recovery/formatting. Actual debug/release/demo outcomes appear in [PROGRESS.md](../PROGRESS.md).

This does not add built-in propagation, generic Result/Option, must-handle values, exception capture, effect inference, resource cleanup, cancellation or practical IO. Result values may be intentionally discarded, as other values can be. Primitive runtime traps still terminate. Copying/tagged storage and coverage costs have not been benchmarked against production alternatives.

## Reversibility and next evidence

No public ecosystem, ABI or permanent type/error model is established. Founding section 26 authorizes isolated experiments; adopting production error/resource/type rules still requires alternatives, concrete evidence and owner approval. Next: exercise explicit results with useful read-only IO and authority/resource boundaries, compare cleanup/propagation ergonomics, investigate generic result/option types and richer coverage, and expose type/variant navigation to editors. Full acceptance gates remain active.
