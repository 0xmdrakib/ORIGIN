# Typed Result propagation in ORIGIN 0.12

Status: reversible source/library/compiler/tooling experiment, specified for this release. This does not adopt a permanent exception, ownership, cleanup, effect or polymorphic error-conversion model. [ADR 0013](DECISIONS/0013-result-propagation.md) records alternatives.

## Source behavior

```origin
import "std:result" as result;

fn read_number(input: Text) -> result.Result<Int, Text> {
    if input == "" { return result.err("empty input"); }
    return result.ok(parse_int(input));
}

fn doubled(input: Text) -> result.Result<Int, Text> {
    let number = read_number(input)?;
    return result.ok(number * 2);
}

print(doubled(""));
```

`std:result` bundles ordinary, read-only ORIGIN source defining `Result<T, E> { Ok { value: T }, Err { error: E } }`, generic `ok`, `err`, `unwrap_or` and explicit `discard`. Import it through an alias. There is no automatic prelude import. A user-defined enum with the same name or fields does not gain propagation behavior. The operator binds to the exact compiler-owned module/type contract, whose declaration ID is derived from its parsed source.

Postfix `expression?` evaluates its operand exactly once. Ok produces its payload as an ordinary typed value. Err immediately returns an error Result of the enclosing function type, preserving its entire E payload, including nested payloads and partial-write state. The enclosing function must return that same standard Result declaration with exactly the same E. Its success T may differ. There is no implicit error conversion; use an explicit match to map errors. Scripts, Unit/ordinary returns, Option and user-defined result-like enums cannot use `?`.

`?` has postfix precedence and composes with fields/indexes: `load()?[0]`, `load()?.field`, and nested `value??` where types permit. Binary operands, arguments, list elements and fields retain left-to-right evaluation. On failure, subsequent operands/arguments/fields/statements do not run and a pending assignment does not commit. Already performed output/host effects are not rolled back. Boolean short circuit still skips an unneeded operand entirely; static checking and conservative host queries inspect all syntactic branches.

An ordinary call returning Err remains a value; propagation requires `?` or an explicit return/match. A bare standard Result expression statement is rejected (E0254). Bind, return, match, propagate, consume it in another function, or call `result.discard(...)` to acknowledge intentional disposal. This check is **not** a general must-handle or affine-use proof: unused bindings, aggregates, generic consumers and legacy user/IO enums have no global consumption obligation. `discard` does not catch traps.

Primitive failures remain terminating diagnostics. In the example above, invalid nonempty input can trap in `parse_int`; `?` does not catch it. For recoverable parsing, import `std:number` and call [`parse_decimal`](COLLECTIONS.md#recoverable-decimal-input). Arithmetic/assert/bounds/fuel/value/IO-host diagnostics are not automatically converted into Err.

## Static checking and bounds

Generic bodies remain rigidly checked. Error parameters owned by different declarations or positions are distinct; a body cannot assume A equals B. The operator contributes the enclosing error type as local inference context to its immediate generic call/constructor. An expected success type supplies full Result context. Ambiguous success/inner error parameters still require annotations or explicit arguments; there is no global inference, Any or default error type.

Every operand and branch is checked even when runtime short circuit would skip it. Normal successful fallthrough still needs an appropriate return; a potential error exit does not satisfy the success return requirement. Propagation chains are checked iteratively and stop at type depth/32 operators (E0253), including malformed deeply nested input. Existing parser/execution/application and generic work/depth bounds remain separate. The interpreter uses a private propagation control signal, caught only at the current function boundary after argument evaluation, distinct from diagnostic traps. Frame/depth cleanup runs on either path. This is ordinary early return, not an exception unwinder or a resource destructor policy. The interpreter erases generic arguments and can move the existing Err value; a future representation-aware backend must construct the target Result<U, E> error variant according to its own layout rather than assume Result<T, E> and Result<U, E> have identical representation.

| Code | Meaning |
| --- | --- |
| E0250 | `?` outside a function returning standard Result |
| E0251 | Operand is not the exact standard Result type |
| E0252 | Fully checked operand and enclosing error types differ |
| E0253 | Propagation chain/context exceeds the type-depth bound |
| E0254 | Bare standard Result expression is discarded |

Existing generic E0203/E0240/E0242/E0243 diagnostics may reject conflicting, wrongly applied, ambiguous or excessive inference before operator validation. Source spans remain exact UTF-8 byte ranges.

## Source authority and tooling

The bundled registry now owns `std:io` and `std:result`. Both count toward normal graph/source limits, cannot be project entries, cannot be overridden or edited through project/editor APIs, and have exact read-only virtual documents. Result's URI is `origin-stdlib:/result.origin`. Copies under ordinary file paths are ordinary user declarations and do not become the canonical protocol.

Syntax is `origin.syntax/0.9`, standalone semantic/inspection/rename families 0.10, project families 0.7, and recovery 0.5. Diagnostics/execution stay 0.8, format 0.3 and host effects 0.1. Old rename revisions are explicitly rejected. The question token and `propagate { operand, operator }` AST retain precise source positions.

Every checked semantic model now includes `propagations`, empty when absent. Each operator reports operand/operator spans, its enclosing function ID, operand/return/value/error types, and exact success/error variant/field IDs. A normal `propagate` reference at `?` targets the read-only Result declaration. Inspector clients can verify type/contract relationships against the complete source graph; no hidden unversioned inference state becomes authority. Formal schemas narrow operand/return applications to canonical Result with two arguments; cross-field type equality/source binding is independently checked by the demonstration client.

Project rename compares mapped propagation types, function/variant/field identities and source spans after reparsing/checking. Operator definition navigates to bundled Result; operator hover reports the instantiated success/error types and enclosing return. Versioned Unicode editor overlays, broken-source rejection, repair and read-only protections share the existing LSP path. Conservative host-effect queries remain declaration-based and exclude error exits/traps from their three-tag universe.

## Real-file task and evidence

`examples/propagation` reads UTF-8 rows, parses checked signed numbers, sums nonblank rows and exclusively creates a report. Read/row/write adapters return standard Result with an application Error enum. Write errors retain created/acknowledged-byte fields. `read(path)?`, `number(line, index)?`, `sum(input)?` and `write(output, text)?` compose the task. The caller handles the final result. Earlier examples that collect errors and continue remain available; this task intentionally fails fast before publication after a bad row.

```powershell
cargo run --offline --locked -- project-run examples/propagation/main.origin --allow-read DATA --allow-create OUTPUT
cargo test --offline --locked --test propagation --test editor
python -X utf8 tools/propagation_demo.py
python -X utf8 tools/verify.py
```

DATA/OUTPUT must be existing explicit roots. Without grants, the example handles AuthorityDenied. Existing files are preserved. Canonical-path checks retain the [IO experiment's](IO.md) race and sandbox limitations; propagation supplies no authority, automatic cleanup, overwrite, atomic publication or physical rollback.

Evidence includes 21 targeted source tests, 81 generated comparisons against manual match plus independent expected traces, 64 actual-file Python sum oracles, separate missing/invalid/overflow/denied/existing-file cases, preserved post-write trap ledgers, exact metadata, checked copied-project rename and a real framed Unicode LSP client. The full gate is recorded in `artifacts/verification/latest.json`. Finite tests are not a type-soundness proof, performance comparison or production security certificate.

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.
