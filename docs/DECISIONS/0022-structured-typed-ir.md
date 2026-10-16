# 0022: Structured typed execution lowering

Status: provisional implementation experiment, package 0.21. This does not adopt an authoritative semantic graph, bytecode ABI or long-term backend. Founding section 26 continues to govern permanent commitments.

Problem: checked types and resolved bindings existed alongside a source-AST interpreter, while target execution still depended on source names and repeated structure. A future backend also needs actual generic arguments, closure environments, resource boundaries and source attribution rather than repeating source inference.

| Alternative | Benefit | Cost / evidence needed |
| --- | --- | --- |
| Continue executing AST only | Existing behavioral oracle | Resolved/type information is not organized for target execution |
| Annotate the source AST in place | Fewer representation structures | Couples source/edit facts to target changes; retains recursive target walks |
| Flat structured typed IR with slots and interned types | Explicit identities/environments, complete current lowering and target-neutral control structure | New lowering, bounds, consistency checks and equivalence corpus |
| Immediately select SSA plus LLVM/Cranelift/Wasm | Earlier machine execution experiment | Target/ABI/ownership choices before an assessed lowering boundary |

Implement the flat structured experiment, preserving checked source as ground state. Keep bodies generic, retain resolved instantiation seeds and use finite nominal/type IDs. Make closure/frame/resource/source boundaries explicit. Keep serialized IR as inspection data that cannot construct checked execution.

First verify complete supported lowering with a reference-only reconstruction, source/semantic joins, malformed-row tests and physical IO comparisons. Retain a direct operation evaluator and target selection as subsequent work. [TYPED_IR.md](../TYPED_IR.md) specifies the experiment, bounded checks and the limits of the roundtrip evidence. No native-speed or separate-VM claim follows from these results.
