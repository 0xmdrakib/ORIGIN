# Provisional structured typed execution IR

Package 0.21 adds `origin.ir/0.2`, a compiler-produced execution representation for the full currently admitted source subset. It has flat operation and type tables, resolved function/field/variant IDs, per-function local slots, explicit capture mappings, generic instantiations and file-local UTF-8 source ranges. This is a reversible lowering experiment. Source and checked semantics remain authoritative; the IR is neither a permanent ABI nor the project's final semantic representation.

```powershell
cargo run --offline --locked -- ir examples/algorithms.origin --json
cargo run --offline --locked -- project-ir examples/writers/main.origin --json
cargo run --offline --locked -- run examples/algorithms.origin --ir-reference --metrics --json
cargo run --offline --locked -- project-run examples/writers/main.origin --ir-reference --explicit-io --allow-read INPUT_ROOT --allow-create OUTPUT_ROOT --json
```

`ir` and `project-ir` lower checked source without executing it. The Rust APIs are `Compilation::lower_ir[_with_limits]` and `ProjectCompilation::lower_ir[_with_limits]`. Only the compiler can construct `CheckedIr`; `document()` exposes an immutable query. No IR deserializer, executable-document loader or source-text bypass exists. `validate_document` audits a document without promoting it to checked execution.

## Representation and source correspondence

All numeric IDs are indexes local to one document. They change as source/lowering changes. Sources retain exact text and normalized file or sealed `std:*` identity; standalone input uses `<source>`. Each location selects a source plus a half-open UTF-8 byte range. Runtime linkage names are separately derived from the source module/name, preserving existing nominal names and logical-weight rules.

Types form an interned DAG: primitive, List, structural function, nominal instance and rigid parameter. Children precede parents. Nominal instances point to finite declaration headers and argument types, without expanding recursive record/enum payload definitions. Field templates, variant payloads and generic parameter owners remain available to future targets. The type table is deterministic and contains no duplicate entries. `type_intern_hits` counts reuse during lowering; it is not a memory saving or speed measurement.

The checker retains resolved type-argument seeds for named function calls and references, including inferred and explicit phantom arguments. These Rust-readable seeds do not add fields to the semantic wire document. Their serialized type sizes participate in the analysis type budget. The changed counter scope advances standalone inspection to 0.18 and project inspection to 0.15; semantic/rename families retain 0.17/0.14. Syntax/recovery, effects, diagnostics/execution and format revisions are unchanged.

Each function has a contiguous operation range, a signature, parameter/capture slots, all local slots and a root block. Named bodies remain generic and rigid; IR call/reference rows carry instantiated arguments. Closure code inherits its creator's generic parameter environment and maps parent slots to immutable capture slots. Original binding IDs remain visible, including when copied into another frame. Slot IDs are local to their owning function.

Operations cover all current literals, loads, named references, closures, lists/text indexing, fields, constructors, variants, propagation, operators, direct/intrinsic/value calls, bindings/stores, nested scopes, branches, loops, exhaustive matches, using, break/continue/return and discarded expressions. Constructor field and argument order is preserved. Short-circuit Boolean nodes, branches and loops require structured evaluation; table order alone is not an instruction execution schedule. The graph currently preserves the source tree, with exactly one parent per operation and one root per function; future SSA sharing requires an explicit migration.

Block cleanup lists distinguish local/iteration/pattern/resource slots from frame parameters/captures. Using retains its closed read/write protocol and both branch bodies. Entry-only bootstrap and owner-finalizer flags remain attached to named functions. No resource ownership, allocation, effect or backend policy changes are introduced by this representation.

## Bounds and validation

IR limits default to 524,288 metadata units and 262,144 unique type rows. Units count operations, functions, slots, declaration/field/variant headers and rigid parameter headers. Trusted hosts may configure these two caps; source and CLI flags cannot. Existing source/analysis/type-expansion limits still apply. E0701 reports IR capacity exhaustion; E0700 reports a lowering/representation invariant failure. Failed lowering returns no checked IR.

The validator checks source/ID bounds, closed source contexts and sealed standard sources; unique/topological types; nominal and generic arities; header ownership; function/slot/signature consistency; operation categories, ranges, ownership and unique parents; source token correspondence; instantiated call/field/constructor types; match coverage; capture mapping; lexical cleanup membership; resource protocol types; and propagation/return agreement. It also checks selected entry/finalizer boundaries. This is a representation consistency audit, not a replacement source checker, complete dominance/ownership proof, or a verifier that authorizes arbitrary executable IR. In particular, source lexical visibility/control-flow rules remain established by the checked frontend.

These caps account for specific representation work rather than exact physical heap, CPU time or process isolation. The flat data can grow; the serializer and source snapshots have their own costs. No machine target layout, calling convention, register allocation or stable bytecode has been chosen.

## Reference roundtrip and actual evidence

`--ir-reference` reconstructs a runtime-only AST exclusively from the IR's operation, slot, declaration and function tables, then executes the existing interpreter. The original source AST is not carried through that reconstruction. Type annotations are erased only at this reference boundary. The option verifies lowering; **it is not a separate IR VM, optimization or native/Wasm backend**. Normal execution remains the reference AST interpreter.

The roundtrip preserves expression/statement/block boundaries, closure capture names and byte positions, module linkage names, evaluation order, cleanup paths and runtime error attribution. Empty record calls retain their call form so their existing logical-work charge is preserved. `--metrics` still measures reference interpreter execution; lowering and reconstruction happen before its elapsed-time interval.

Rust regressions lower every example admitted by the current project loader, compare its result or diagnostic, exercise 64 generated generic/closure/list programs, compare logical execution metrics and test malformed representation rows and inclusive capacity boundaries. The independent `tools/ir_demo.py` consumes numeric IDs/type/capture tables, joins IR expression types and binding targets against the semantic snapshot, checks 24 seeded output pairs against Python oracles, and compares Unicode failures/metrics. It runs real granted reader/writer IO in separate fresh roots and compares output, file bytes, effect ledgers and returned-error prefix/abort behavior. Original example/source files remain untouched.

Per-run `samples/measurements/ir.json` records representation counts and JSON size. These are workload observations, not general compiler/IR memory or speed claims. The closed schema is maintained in `tools/ir_schema.py`; the contract audit checks the published schema against that generator and fresh CLI samples. Cross-table/source invariants are verified in Rust and the independent consumer, beyond the local JSON Schema keyword subset.

Package 0.22 delivers direct slot/operation evaluation and its separately assessed control/resource corpus. Target experiments and measured optimization follow under the same full scope. The full native/Wasm, systems, services, frontend, concurrency, ecosystem and usability acceptance gates remain attached to the unchanged execution plan.

A virtual-project boundary regression combines a 1,024-byte module path and a 256-byte type name. Display names use `::` (1,282 bytes), while runtime linkage uses `#` (1,281 bytes). Both actual inspection and IR documents are audited as generated samples, including a one-byte-too-long display-name negative. The test requires no long filesystem path to be created.

Package 0.22 adds a direct evaluator (`--ir-vm`, `CheckedIr::run`) that consumes these tables without AST reconstruction/fallback. The reference roundtrip remains available. See [DIRECT_IR.md](DIRECT_IR.md) for indexed frame/closure/resource behavior, capacity admission, comparisons and execution/diagnostic revision 0.14.

Package 0.25 advances the query to revision 0.2 with structured `for {slot, collection, body, site}` and immutable `iteration` slots. The validator checks List/Text element agreement and that the loop body clears its iteration binding. Collection evaluation precedes all per-element binding/iteration ticks. [ITERATION.md](ITERATION.md) documents equivalent AST/reference/direct/native behavior.
