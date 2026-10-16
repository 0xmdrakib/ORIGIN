# 0028 — Process-level comparative performance evidence

Status: experimental 0.27 integration, 2026-10-14. The exact finalized full-gate report/source archive establishes verification status. No permanent backend, representation, optimization or performance policy selected.

ORIGIN has internal logical counters, execution-only timing, a direct IR runner and compiled native control flow. Those observations cannot describe inclusive startup/frontend costs or physical process memory, and interpreter helper comparisons cannot establish broader language performance. The next useful evidence needs a disclosed process boundary and independently checked workloads.

| Approach | Benefit | Boundary |
| --- | --- | --- |
| Keep only internal execution timing/counters | Low overhead; precise declared interval and deterministic logical costs | Excludes launch/frontend/output; logical weight is not physical memory and foreign runtimes do not share the counter model |
| Fresh serial processes plus OS high-water counters | Same observable launch-to-exit envelope, catches short-process peaks, retains exact results/commands | Startup and caches can dominate; platform memory counters differ and do not measure steady-state JIT or a summed process tree |
| Periodic RSS polling | Familiar sampling and possible time-series profiles | Misses short peaks/processes; polling overhead and cadence influence evidence |
| Persistent in-process/JIT microbenchmarks | Useful for warmed steady-state kernels and fine-grained throughput | Different lifetime/optimization boundary; must be a separately designed suite |
| Large external benchmark framework | Broader established statistics/workloads | Additional dependency/tooling scope and workload assumptions; does not eliminate disclosure/correctness requirements |

Implement a bounded fresh-process suite beside existing execution measurements. Compare release ORIGIN AST/direct IR/native with Python, Node and optimized Rust on minimal output, bounded recurrence and flat copied-Int-list mutation. Check exact plain output with host oracles before accepting samples. Keep ORIGIN's normal limits and disclose fixed literal versus argument-input, tagged-value, copy, checking and runtime-policy differences. Use two warmups, nine serial rotating rounds and raw min/median/max; no speed threshold or universal ranking.

Separately generate increasing function/module source graphs and measure inclusive check/native-emission process costs. Preserve generated inputs, versions, commands, raw observations, source/executable hashes and native build receipts. Tool report revisions remain separate from compiler wire compatibility.

Use Windows process peak working set and peak commit charge as distinct counters under the [Microsoft memory-counter contract](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters). Use `wait4` child usage on supported Unix hosts with explicit platform units, following [Linux resource usage](https://man7.org/linux/man-pages/man2/getrusage.2.html) and the [Darwin kernel implementation](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c). Do not label a Cargo parent's counters as combined rustc/linker memory or confuse commit charge with physical residency/pagefile traffic.

Founding section 26 permits this reversible evidence tool. Actual results can guide the next bottleneck investigation without hardening a backend choice or reducing the original performance ambition. Broader applications, sustained/tail latency, steady-state JIT, cold-cache protocols, allocation/whole-build memory, Wasm and cross-platform comparisons retain their own acceptance requirements. [PERFORMANCE_SUITE.md](../PERFORMANCE_SUITE.md) defines reproduction and interpretation.
