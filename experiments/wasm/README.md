# One-shot Wasm experiment

This closed corpus adds real `wasm32-unknown-unknown` compiled execution to the
bounded language prototype. `cases.json` retains 27 virtual-storage cases and
eight arithmetic, flow, collection, diagnostic, large-snapshot and checkpoint cases. Each runs
as a separate module instance in both debug and release guest profiles. Current
AST, direct IR and compiled native reports provide exact semantic and logical
counter comparisons; elapsed time is observed separately.

The guest receives only a bounded virtual-volume configuration. It imports a
monotonic clock; explicitly instrumented builds additionally import a checkpoint
after an accepted language print marker. It has no OS filesystem, source loader,
reset, arbitrary-pointer free operation or ambient host API. Memory-only finish
does not promise disk durability. Normal language errors retain actual byte
prefixes and cleanup reports. Engine traps and terminated Workers have no final
virtual-storage or cleanup observation.

`tools/build_wasm.py` retains checked source, the current compiler/runtime graph,
the offline prepared and then locked dependency graph, actual target standard
library/linker inputs, Cargo logs, module hashes and verified import/export and
memory inventories. The linker uses a 16 MiB stack first and a 512 MiB maximum;
initial memory is determined by the linker. Both profiles explicitly abort on
panic. Node runs use the real BigInt monotonic clock and a parent-owned deadline.

Separate adversarial binary probes rewrite only a retained compiled module's run
body or clock import. They demonstrate actual Engine rejection/trapping and the
linear-memory ceiling, rather than claiming to be compiler-built programs or
proof of live heap/RSS behavior. Their mutation recipe and parent/derived hashes
are retained independently. Instrumented Worker termination follows an actual
acknowledged virtual write before finish; its missing final report is intentional.

This is an experimental host/target contract, not a permanent language ABI or a
general browser portability claim. Browser execution has its own actual harness
and evidence, distinct from Node results.
