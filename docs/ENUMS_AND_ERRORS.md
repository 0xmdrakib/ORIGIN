# Experimental enums, exhaustive match and recoverable user errors

Implemented in package 0.7.0. These rules describe a reversible algebraic-data experiment, not ORIGIN's permanent typing, exception, resource or effect foundation. [ADR 0007](DECISIONS/0007-exhaustive-variants.md) records the alternatives and remaining decision gates.

```origin
enum NumberResult {
    Ok { value: Int },
    Err { message: Text },
}

fn consume(result: NumberResult) -> Int {
    match result {
        NumberResult::Ok { value: number } => {
            return number;
        }
        NumberResult::Err { message: reason } => {
            print(reason);
            return 0;
        }
    }
}

print(consume(NumberResult::Ok(value: 42)));
```

## Definitions and construction

An enum is a top-level nominal type with 1–1,024 named variants. A variant has zero fields (`Empty`) or an explicitly typed braced field list (`Data { values: List<Int> }`). Variant declarations and their fields allow trailing commas. Variant names belong to the owning enum, and payload field names belong to their variant. Independent enums may reuse variant names and independent variants may reuse field names. Enum names share the module record/function/import/intrinsic namespace and cannot use primitive type names. Duplicate variants/fields are errors.

Types use `Outcome`, `models.Outcome` and `List<models.Outcome>`, as records do. All record/enum headers are collected across the reachable graph before payload/function signatures are resolved. Forward and recursive record/enum types, cyclic imports and multiple aliases retain finite canonical declaration identities. Equal-shaped distinct enum declarations are incompatible. Declared recursive types are not necessarily finitely constructible; no null/default/never-type semantics are added.

Construction uses `Outcome::Accepted(value: 42)` or `models.Outcome::Empty()`. `::` selects a variant within a type; `.` selects a module member or record field. This prevents a local enum variant from being confused with a qualified module function. Every declared payload field must appear exactly once with the matching type. Payload initializers evaluate once, left to right in source order. Positional enum arguments are not supported. Empty Lists inherit the payload field's expected type. All variants of a declaration produce the same enum type.

## Matching and control flow

`match expression { Type::Variant { field: binding } => { statements } ... }` is a statement. The expression must have an enum type and evaluates once. Each arm names a variant of exactly that type, with optional module qualification. Each declared variant must occur exactly once. Missing cases and duplicate cases are errors. All arms are type/flow checked, including unselected ones. There are no top-level wildcard arms, guards, nested/literal/list/record patterns or match expressions yet.

Each payload field must be named once in the pattern. `field: name` creates an immutable arm-local binding; `field: _` discards it without creating a symbol. Missing, unknown or duplicate fields are errors. Pattern bindings cannot shadow an active local or module callable/type; equal names in separate arms are independent. Ordinary `_` identifiers outside a pattern retain their existing behavior. No payload field can be accessed directly on an enum value; matching first establishes its variant. A copied mutable local can be created inside the arm when updates are needed.

Only the selected arm runs. Arm scopes are discarded on normal completion, return, break, continue or runtime failure. Pattern bindings are recreated on each loop iteration. Break/continue still target the lexically enclosing loop. Return propagates to the current function. Exhaustive arms contribute the union of their possible exits: if every arm returns, a non-Unit function has no fallthrough through that match. If any arm can fall through, the function still needs a later return. Statements after a guaranteed match exit are unreachable.

The interpreter evaluates the selected payload as independent copied values. Matching and arm selection consume the shared step budget; no separate unbounded matching engine is introduced.

## Values and development bounds

Enums compose with copied records and Lists. Equality requires matching nominal enum types and compares the selected variant and payload structurally. Print/`to_text`/equality require the entire reachable record/enum type graph to exclude Unit fields, including variants not currently selected. A zero-field variant is an enum value, not a Unit-typed field. Graph checks visit finite type IDs and terminate on cycles.

Diagnostic rendering uses `Accepted{value: 42}` or `Empty{}`, sorted payload field names and JSON-escaped nested Text. Type names are not printed. Renaming a variant changes its rendered tag and renaming a payload field changes its label. This is not JSON serialization or a stable ABI/data format.

The joint value nesting limit is 64 record/enum/List containers. Each container has at most 4 MiB recursive logical weight. Enum weight is 32 plus private runtime type-key and variant-name UTF-8 lengths, plus each payload field-name length and child weight. Construction checks weight/depth; the shared 64 MiB value-work budget is charged before copying tag/field keys. Whole enum replacement through record/List paths uses existing ancestor preflight/cache updates. Text/output limits, source/type/parser/evaluation-depth limits, List counts and 10,000 interpreter steps remain. These are bounded development protections, not a production memory proof or sandbox.

## Compiler inspection and edits

Current generic-aware wire revisions are listed in [GENERICS.md](GENERICS.md). The enum experiment introduced syntax revision 0.7. Syntax adds `program.enums`, variant constructor expressions, variant patterns and match arms. Unresolved annotations still use Named syntax. Checked types add `{"Enum":{"id":DECLARATION_ID,"name":CANONICAL_NAME}}`.

Checked models add enum descriptors with ordered variant IDs and ordered payload field IDs. Symbols include `enum`, `variant` and immutable `pattern_binding`; payload fields use existing `field` symbols. Enum/variant scopes own those declarations. Arm scopes use `m<pattern-start-byte>` (file-qualified in projects) and cover pattern plus body. Type names reference their declaration, constructors reference variants/initializer fields, and patterns reference variants/payload fields using role `pattern`. Bindings have ordinary read references in their body. Module qualifiers in constructors and patterns appear in project module-reference metadata.

Rename supports enum types, variants, payload fields and pattern bindings. It reparses/checks every reachable source, maps all declaration IDs through offsets, compares nominal types/signatures and enum variant/field membership/order, then compares reference targets/roles. Collisions, reserved keywords, stale snapshots and previous protocols are rejected. Turning a binding into `_` is rejected because it removes a declaration. Previews do not write sources or prove arbitrary behavior. Tests/demos execute specific examples independently.

| Code | Meaning |
| --- | --- |
| E0230 | Unknown enum variant, non-enum variant selection or enum call without a variant |
| E0231 | Empty enum or variant count above 1,024 |
| E0232 | Duplicate variant declaration |
| E0233 | Non-exhaustive match |
| E0234 | Duplicate variant arm |
| E0235 | Match scrutinee is not an enum |

Existing field, nominal-type, immutable-binding, flow and runtime-limit diagnostics also apply. Payload field limits use E0226; unknown/duplicate/missing fields use E0221/E0222/E0223.

## Executable error experiment

`examples/errors/numbers.origin` defines NumberResult and NumberError enums. Its ORIGIN-written parser returns typed Empty, Invalid(position) and Overflow failures instead of invoking terminating `parse_int`. It trims input, accepts an optional ASCII sign and decimal digits, and accumulates negatively with prechecked cutoff/last-digit bounds to handle the minimum signed Int. Invalid positions count Unicode scalars in the trimmed token, starting at zero; they are not original file spans. Arbitrarily long input can still exhaust the development step budget.

`examples/errors/main.origin` processes seven valid/invalid/overflowing inputs, retains four valid numbers, records three messages and prints `all rows processed`. Errors are ordinary user data. The caller can handle, propagate by returning, transform or discard such values. Package 0.11 adds user-defined generic containers; 0.12 separately supplies imported canonical `std:result` and `?`. There is no automatic prelude, general must-handle proof, exception/unwinding mechanism or catching of interpreter/primitive diagnostics. Existing `parse_int` and assert failures still terminate execution and discard buffered output. Package 0.9 separately adds explicit-grant UTF-8 file IO; network IO and cleanup/cancellation semantics remain unimplemented.

`python tools/errors_demo.py` saves actual CLI AST/inspection, separate type/variant/field rename requests/previews, copied projects, format previews and executions under `artifacts/enum-demo/`. The example renders numbers/messages rather than raw enum tags, so its three rename demonstrations preserve complete output. Original sources remain unchanged. Tests include 731 independently checked parse inputs, nominal/exhaustiveness/flow/scope/copy/order/metadata/rename/limit regressions, a 2,000-enum cyclic graph and UTF-8-aware source mutations. Actual command results are in [PROGRESS.md](PROGRESS.md); finite tests are not soundness or production-readiness proofs.

Package 0.11 adds source-owned generic records/enums/functions, scoped parameter navigation and checked edits under these existing rules; see [GENERICS.md](GENERICS.md).

Package 0.12 adds compiler-owned `std:result`, postfix propagation, bare-result acknowledgement and typed operator tooling; current revisions and exact rules are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). Legacy IO enums and their authority/physical-effect semantics remain compatible.
