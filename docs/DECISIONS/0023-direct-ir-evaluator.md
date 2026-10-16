# 0023: Direct indexed execution of structured IR

Status: provisional experiment, package 0.22. This does not select a stable bytecode, value ABI, production memory policy or long-term backend under founding section 26.

Problem: the 0.21 roundtrip assessed lowering but still reconstructed runtime AST before execution. Resolved operations/slots/call targets need an actual evaluator and separately assessed cleanup/metering behavior before machine-target experiments.

| Alternative | Benefit | Cost / evidence needed |
| --- | --- | --- |
| Continue the AST roundtrip only | Established lowering oracle | Does not execute numeric slots or IR dispatch |
| Direct structured IR evaluator with indexed frames | Uses resolved calls/bindings; complete current control/resource paths | Separate dispatch/cleanup code, bounded allocation and differential corpus |
| Compile a new bytecode immediately | Compact instructions and possible dispatch improvements | Instruction/source-map/stack/verification decisions before evaluator equivalence |
| Direct native/Wasm emission now | Earlier target experiment | Must also specify layout, ABI, host bridge and diagnostic/effect mapping |

Implement the direct structured evaluator while retaining AST and roundtrip references. Share primitive values, host IO, metering and ordered native list loops; keep control/frame/call/resource dispatch separate. Admit aggregate frame slots before allocation and expose limits/peaks; do not silently fall back when the quota is exceeded. Preserve source/error/cleanup and logical-cost behavior in differential tests.

Compare physical IO and returned/trapped exits, preserve preexisting host resources, collect raw release observations without timing pass thresholds, and revise execution/diagnostic schemas for VM observations. [DIRECT_IR.md](../DIRECT_IR.md) defines scope and evidence limits. Native/Wasm/backend strategy remains a later compared experiment and any permanent commitment still needs the owner's decision.
