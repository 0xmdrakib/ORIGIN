# Reproducible process and compiler measurements

Status: experimental 0.27 integration. The exact finalized verification report, preserved source archive and measurement artifacts establish what ran and its results. Earlier 0.26 verification belongs to that archived source. This suite advances package 15 and acceptance gate A07; it does not establish a universally fastest language or close the wider performance requirements. [ADR 0028](DECISIONS/0028-process-performance-evidence.md) compares the measurement approaches.

## Reproduce

```powershell
python -X utf8 tools/performance_demo.py
```

Use the pinned ORIGIN build and platform linker described in [QUALITY.md](QUALITY.md), with Python, Node.js and Rust available. The full verification runner builds the required ORIGIN binaries before invoking the client. The client creates isolated generated programs/build artifacts under the normal artifact directory; original sources remain intact. `measurements/process.json`, report revision `origin.process-measurements/1`, retains exact commands, versions, input/source/binary hashes and build receipts. Actual compiler result samples are separate under `performance-demo`; native build products/receipts are under `performance-builds`. Native builds use the existing offline locked helper; the separate Rust baseline is compiled once with `rustc -O`, with its command/build wall time retained separately.

The process suite complements the existing [execution counters and native-list comparisons](NATIVE_LISTS_AND_METRICS.md). Internal `elapsed_ns` covers runtime execution and cleanup; process wall time additionally includes launch, source/frontend work where applicable, runtime startup, output and termination. It also includes the parent's observer/drain/reaper overhead. Linux/Darwin reaping uses a recorded 1 ms polling interval; this is part of that observation boundary. These two intervals must not be combined or compared as if they measured the same work.

Installed commands retain their discovered absolute invocation paths, including symlink names. Resolving a Unix `rustc` proxy to its `rustup` target can change command dispatch; see the [Rustup invocation-name documentation](https://rust-lang.github.io/rustup/dev-guide/tips-and-tricks.html#rustup_force_arg0). Executable hashes still identify the bytes reached through that path. Command regressions invoke the installed compiler, reject missing tools and, on Unix, execute an actual symlinked multicall fixture. The Unix regression is explicitly skipped on Windows; this does not establish Unix execution evidence.

## Correctness-matched execution workloads

| Workload | Sizes | Purpose |
| --- | --- | --- |
| Minimal output | `print(42)` | Inclusive short-process/startup observation, with a checked output |
| Bounded integer recurrence | 32, 64, 128 | Repeated integer/control work under each implementation's normal policy |
| Flat Int list copy and mutation | 256, 4,096, 32,768 elements | Construction/copy/update work where the copy remains intact after original mutation |

The seven retained cases have six execution paths: release ORIGIN AST, release ORIGIN direct IR VM, compiled ORIGIN native, Python, Node.js and optimized Rust. [The retained fixtures](../experiments/performance/README.md) define recurrence updates `v = (v * 48271) % 2147483647` from seed 1; the client independently checks with modular exponentiation. The copy case constructs `[0, ..., N-1]`, copies it, mutates the original's first element to −1, then prints the copy's length/first/last and the original's first. A nonzero exit, unexpected stderr or wrong result invalidates the case; a fast wrong answer cannot become a timing sample. ORIGIN keeps normal checking, fuel, value-work, frame, output and resource bounds.

ORIGIN fixtures contain fixed literals, while comparison programs accept a workload and size through arguments. That difference, argument parsing and runtime startup are visible parts of the measured commands. ORIGIN's checked tagged values and bounded copies differ from Python objects, JavaScript arrays/numbers and Rust vectors/native integers. The selected bounded recurrence fits the compared integer semantics; a flat Int container copy is not evidence about recursive aggregates, aliasing or garbage collection. Rust uses `black_box` at input/container boundaries and `-C overflow-checks=on` alongside `-O`, without promising that optimization decisions match another implementation.

For each case, run two warmups per path and nine recorded samples in serial, rotating the path order between rounds from the retained order seed 2701. Every sample launches a fresh process. Warmups can affect operating-system caches, but they do not retain a Node process's JIT state into the next sample. The report keeps the order and raw observations, plus min/median/max and median absolute deviation summaries. No timing or memory ratio is a pass threshold. Background activity, scheduler placement, processor power state, caching and antivirus can still affect the results.

## Compiler/frontend scaling

Generate six ordinary checked source graphs at function counts 32/128/512 and reachable module counts 1/8/32. Measure inclusive process wall time and supported process peak memory for `project-check --json` and `project-native --json`, retaining repeated payload hashes. Retain exact generated inputs, source/module counts, commands and output hashes so a larger workload cannot silently become a smaller measured input.

These measurements include CLI/source loading, parsing, checking and whichever lowering/emission the command requests. Native emission also includes generated-source serialization/output transport. They are not isolated parser/typechecker timings, an incremental editor latency result or end-to-end native Cargo compilation measurements. Native build receipts preserve the separate build context. Measuring a Cargo parent would not establish peak memory across all rustc/linker descendants.

## Process memory meanings

`tools/process_measure.py` uses operating-system high-water counters instead of periodically sampling a short-lived process. Its result names `wall_ns`, `peak_working_set_bytes`, `peak_commit_bytes`, `memory_backend` and `memory_scope`. Missing/failed required peak counters reject measurement; Unix commit is explicitly null. Unsupported hosts, launch/capture errors, timeout and combined stdout/stderr capacity failure are errors rather than zero samples. Windows currently requires CPython's retained `Popen._handle`; the helper owns `wait4` reaping on Linux/Darwin instead of consulting a cumulative parent `RUSAGE_CHILDREN` maximum.

| Host | Reported observation | Meaning |
| --- | --- | --- |
| Windows | Peak working set | Resident working-set high-water mark for the measured process, in bytes |
| Windows | Peak commit charge | `PeakPagefileUsage`, a separate lifetime peak commit charge in bytes; it is not resident memory or bytes physically written to a pagefile |
| Unix with `wait4` | `ru_maxrss` and unit conversion | Per-waited-child resource usage; retain platform provenance and normalize only a known unit mapping |

Windows uses the retained child handle with `K32GetProcessMemoryInfo`; the counter definitions are in Microsoft's [PROCESS_MEMORY_COUNTERS contract](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-process_memory_counters) and [GetProcessMemoryInfo interface](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo). Working set can include shared resident pages; commit and resident peaks can occur at different instants. Neither value is an exact Rust heap/allocation count or ORIGIN logical value weight.

Linux `ru_maxrss` is expressed in KiB; Darwin's current kernel assigns the resident byte high-water value directly. The runner must preserve this platform distinction. See the [Linux resource-usage contract](https://man7.org/linux/man-pages/man2/getrusage.2.html) and [Apple XNU resource implementation](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_resource.c). These counters are not a summed simultaneous process-tree peak; child/grandchild accounting differs by platform and cannot substitute for a separate whole-build memory method. Unix measurement code requires actual Unix execution before a portability claim.

Linux's child lifetime peak can include memory inherited from the supervisor before `exec`. Allocation-delta regressions therefore launch a fresh measurement supervisor so large audit fixtures from other tests cannot set both observations' baseline. The observed counters and the allocation assertion remain unchanged; this is not a subtraction of parent memory from reported results.

## Evidence and interpretation

The measurement artifact is a versioned tooling report, separate from public compiler semantic/execution schemas. It records warmups, sample count/order, exact stdout, elapsed process time, supported peak counters and their source, workload inputs, host/tool environment and source/executable/build hashes. The complete gate archives the client, baselines and runtime source used for those observations. Hash association supports review/reproduction; it is not an authenticated performance attestation.

The 37-stage gate plan includes the client and a separate independent performance report audit. Verification checks correctness, complete path/case coverage, sample counts, counter provenance, positive/finite observed values where supported, retained artifacts and rejection/failure paths. The independent audit recomputes statistics/order, expected outputs and artifact hashes rather than accepting producer summaries. The final source-bound report determines the actual executed checks. Timing summaries describe this run; nine samples do not justify p99 latency, steady-state JIT throughput, statistical significance, cold-cache behavior, universal speed/security rankings or future-host predictions.

Follow-up performance work remains explicit: broader practical applications, sustained service throughput/tail latency, incremental compile/editor latency, allocation/heap accounting, whole-toolchain builds, native representation/specialization, Wasm/browser targets, cross-platform runs and controlled existing-language comparisons. Optimization must preserve the checked correctness/resource corpus and be driven by reproduced bottlenecks rather than a target ranking.
