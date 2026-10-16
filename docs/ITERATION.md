# List and Unicode text iteration

ORIGIN 0.25 supports `for name in expression { statements }` for `List<T>` and `Text`. It reuses the checked type/control/resource model, with an immutable per-iteration binding and source-visible semantic/IR identity.

```origin
var total = 0;
for value in [1, 2, 3] {
    total = total + value;
}
assert(total == 6);

for scalar in "Aবাংলা🧪" {
    print(scalar);
}
```

`for` and `in` are reserved words. `List<T>` supplies an element of type `T`; `Text` supplies a one-scalar `Text` value. Text iteration follows Unicode scalar order and does not combine grapheme clusters or normalize the source. `range(start, end)` remains an ordinary bounded List-producing intrinsic; no new range syntax or lazy iterator protocol is implied.

## Evaluation, values and scope

The collection expression evaluates once, before the loop binding exists. Its resulting List/Text is an owned value snapshot. Reassigning or updating the source collection inside the body does not change the active iteration. Iterating a function-returned collection calls that function once. A Text cursor walks owned UTF-8 storage and produces one scalar at a time, without assembling a List of all characters.

Every iteration introduces a fresh immutable body binding. Existing no-shadowing rules remain: duplicate names or shadowing an active enclosing binding/function/builtin are rejected; disjoint sibling loop bodies can reuse a name. Body locals and iteration bindings disappear on every body exit. An explicit closure capture copies that iteration's value, so closures retained from different iterations keep distinct snapshots. To change a copied item, create a separate `var` inside the body. The normal type/resource restrictions continue to apply to collection elements and captures.

The collection must have a checked List/Text type (`E0297` otherwise). An empty List literal still needs enough ordinary type context; for example, use `let items: List<Int> = [];`. A loop can run zero times. Returning only inside its body does not satisfy a non-Unit function's all-path return requirement. Generic functions can iterate `List<T>` with rigid `T`, forward values or return explicitly captured closures. Unknown generic `T` alone does not establish an iterable type.

## Control flow and cleanup

Break exits the innermost loop. Continue advances to its next element. Return and canonical Result propagation leave the current function through existing nested control/resource scopes. If a using block surrounds iteration, or a using block executes inside an iteration, its normal all-exit close/finalizer rules still apply. Returned/propagated Result errors and traps preserve their primary error and abort unfinished writers; successful break/continue paths still require writer finalization where the existing protocol requires it.

Per-element work is explicit: after obtaining the next owned item, the runner ticks fuel at the binding-name span, validates/charges that item's existing value weight, and initializes its body binding. The block then applies its existing statement/depth checks. Empty iteration has no element tick or body execution. Collection evaluation retains its normal expression/copy charges. A finite collection can therefore reach the ordinary fuel/work/depth limits; exhaustion is a structured diagnostic at the relevant source site, rather than permission for unbounded execution.

## Semantic and target representation

The semantic model exposes `loop_binding` symbols, inferred element types, immutability, child scope ownership and ordinary resolved reads/captures/indirect calls. Header collection references resolve in the enclosing scope. Checked rename preserves binding identity and rejects reserved names and capture/collision changes. Formatting and syntax recovery understand the new statement/keywords, and LSP navigation/hover/rename operate on the same UTF-8-bound facts with UTF-16 transport positions.

Typed IR revision 0.2 has `for { slot, collection, body, site }` and immutable `iteration` slots. The validator checks the collection's List/Text element type, slot kind/immutability and loop-body cleanup membership. The source frontend remains responsible for full lexical/control-flow checking; the query document is not executable input.

AST, IR-reference and direct IR runners use owned finite iteration state and retain the same logical charges/source diagnostics. Native source revision 0.2/runtime ABI 2 emits an actual Rust `for` loop over opaque owned iteration state and compiled body functions. It does not dispatch IR operations as a fallback. Existing eager direct/native frame admission counts declared iteration slots even for empty loops.

These additions are reversible syntax/runtime experiments. They do not select a permanent iterator trait, borrowing/mutable capture model, asynchronous/generator protocol or memory ABI. Those remain attached to rich reusable code and the full acceptance plan.

## Evidence

`tests/iteration.rs` compares results, exact errors and logical metrics for snapshots, Unicode scalars, nested break/continue, generic returns, per-iteration closures, empty collections and fuel. It checks malformed IR binding/cleanup rows, type/scope/immutability failures, formatter idempotence, syntax recovery, effects and checked rename conflicts.

`tools/iteration_demo.py` adds 32 Python arithmetic oracles across AST/direct/reference runners; eight actual compiled native cases; five physical writer-exit comparisons across all four paths; and typed metadata, rename, format, recovery and Unicode unsaved LSP repair consumers. Per-run generated sources, native build receipts/executables, file bytes, ledgers, diagnostics and metrics are retained by the engineering gate. Shared value/IO primitives limit these to independent control-flow comparisons, rather than independent implementations of every primitive.

The current immutable verification report/source archive is authoritative for actual counts and final status. [ADR 0026](DECISIONS/0026-snapshot-iteration.md) records the choice and alternatives.
