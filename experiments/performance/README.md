# Bounded process-performance fixtures

These seven cases supply retained source for the experimental performance client
in `tools/performance_demo.py`. They support measurements of this ORIGIN compiler
and runtime on the recorded host. They do not establish a language ranking,
production performance, or universal security properties.

`cases.json` is a closed workload inventory. Each entry has `name`, `kind`, `size`
and the relative `origin` template filename. The templates are trusted repository
fixtures. The client substitutes the single `__SIZE__` marker with the admitted
decimal integer, retains each resulting source file, and checks output using its
own Python oracle. Expected output in fixture data is not an authority.

| Kind | Sizes | Required ordinary stdout |
| --- | --- | --- |
| `minimal` | `0` | `42` followed by a newline |
| `recurrence` | `32`, `64`, `128` | Final value after N updates from seed 1: `v = (v * 48271) % 2147483647`, followed by a newline |
| `listcopy` | `256`, `4096`, `32768` | Four lines: N, `0`, N−1, `-1` |

The recurrence oracle can independently compute `pow(48271, N, 2147483647)`.
Its largest possible multiplication is `2147483646 * 48271`, below both signed
Int64 capacity and JavaScript's exact-integer capacity. Each baseline performs
the update loop. The list workload creates `[0, ..., N-1]`, explicitly copies
the container, changes the original's first element to `-1`, then observes the
copy's length/first/last and the original's first element. The copied result must
survive mutation; no implementation may substitute an alias for the copy.

The independent baseline programs use only installed runtimes and standard
libraries. Their common argument protocol is `<kind> <size>`; only the seven
inventory pairs are admitted. Invalid pairs emit a usage message to stderr and
exit with status 2. Successful runs emit only workload results with canonical LF
bytes, including on Windows, and no timing or metadata mixed into stdout.

```powershell
python experiments/performance/baseline.py recurrence 128
node experiments/performance/baseline.js listcopy 32768
rustc --edition=2024 -O -C overflow-checks=on experiments/performance/baseline.rs -o artifacts/performance-baseline.exe
artifacts/performance-baseline.exe listcopy 32768
```

The Rust baseline compiles directly with `rustc -O -C overflow-checks=on`; it has
no Cargo project or external dependencies. It uses `std::hint::black_box` at size/seed, container-copy
and observation boundaries to discourage elimination of the workload. That is
an optimization barrier experiment, not proof that every optimizer transformation
is prevented. The client records the exact compile command, sources and binary
hashes. Python uses `list.copy()`, Node.js uses `Array.slice()`, and Rust uses
`Vec<i64>::clone()`. These match the required integer-container copy behavior;
they do not impose identical layouts, allocation strategies or integer storage.

ORIGIN source contains a literal size because this experimental language does
not expose process arguments. The baselines receive their sizes through CLI
arguments. Startup measurements therefore include their argument validation and
runtime startup, while ORIGIN native programs contain the already selected
workload. An optimizing compiler could also exploit ORIGIN's fixed inputs.
Interpretive ORIGIN runs additionally include source loading, checking and
execution setup. Those are separate measured modes, not interchangeable samples.

ORIGIN's default fuel, depth, checked arithmetic, tagged values, logical value
work and runtime policy remain enabled. Baselines do not reproduce that policy
machinery. In the largest list case, the shared ORIGIN kernel admits a range
weight of `32 + 32 * 32768 = 1048608`, below its 4 MiB per-container limit.
Range construction and the independent copy together charge about 2 MiB of
logical work, below the 64 MiB work budget. Range creation uses the bounded
native intrinsic rather than one source statement per element, so this case
does not require raising the 10,000-step source fuel limit. Actual successful
execution and reported counters still need verification on each measured engine.

Process wall time and OS memory measurements describe the complete observed
child process, including runtime and policy overhead. Fresh-process samples
are not evidence that filesystem caches, executable pages or CPU state were
cold. Small-case timings are sensitive to process-launch and scheduling noise;
retain raw repetitions and variability. Compilation timing and executable size
must identify whether dependencies/artifacts were already cached and which
profiles were selected. See the performance client and report for the recorded
measurement boundary and platform-specific memory definitions.

This directory changes no source-language semantics, collection cost policy,
compiler backend commitment or permanent benchmarking standard. It supplies
bounded, inspectable experiments for the full project's performance requirement.
