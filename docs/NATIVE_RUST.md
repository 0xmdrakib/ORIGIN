# Experimental Rust native target

Package 0.29 adds `--virtual-io CONFIG.json --json` to the generated executable using [strict bounded virtual host data](VIRTUAL_IO.md), incompatible with physical grant flags. Native-host remains the default build configuration; portable library compilation is a foundation rather than an exported Wasm/browser target.

ORIGIN 0.23 lowers the current checked source subset to Rust source and uses the pinned local Cargo graph to build a native executable. Branches, loops, expression/statement bodies and calls execute compiled Rust functions. There is no source parser, AST reconstruction, serialized IR loader or operation interpreter on this execution path. The opaque tagged-value, metering and filesystem kernel is shared with the development runners. This is an executable target experiment, rather than a permanent target ABI or an unboxed optimizing compiler.

The language working name is **ORIGIN** and its canonical source extension is **`.origin`**. Native output is `.exe` on the current Windows host; executable naming does not change source naming.

## Review and build

```powershell
cargo build --offline --locked --bins
target/debug/origin.exe project-native examples/hello.origin --json
python tools/build_native.py examples/hello.origin --out artifacts/native-hello --release
artifacts/native-hello/program.exe --metrics --json
```

`native FILE` emits standalone checked source; `project-native ENTRY.origin` resolves the reachable module graph and bundled standard library. With `--json`, both return `origin.native/0.2`, `origin.native-runtime/2`, generated Rust and source-capacity configuration. Without it they print Rust for review. These queries write no executable. Compiler admission, semantic and IR failures are diagnosed before emission.

The build helper keeps generated `src/main.rs`, the Cargo manifest, a copy of the workspace lock plus a local executable package entry, build logs, the executable and a hash receipt inside the requested workspace output directory. Cargo runs `--offline --locked`; it does not select new dependencies. A shared ignored `target/native` directory reuses host dependencies. The executable contains the checked program and source snapshots needed for diagnostics, so its source is inspectable in the emitted artifact and should not be treated as confidential packaging. The native build depends on this workspace's compiler/runtime source and Rust/MSVC toolchain; the final executable does not need ORIGIN source or a compiler to run.

## Generated code and limits

Generated identifiers use numeric IDs exclusively. Every user text, source snapshot, module path, field and nominal name goes through Rust literal escaping. Unicode is emitted with Rust `\u{...}` escapes. User comments and strings cannot become Rust items or expressions. Output grows through an incremental capacity-checking writer; the generated-source limit is at most 32 MiB (trusted hosts may lower it) and exhaustion is `E0801`.

Compiled functions use resolved numeric frame slots and static function-body pointers. Generic type arguments remain checked in IR; this target erases them at runtime rather than generating a distinct machine body for each instance. Immutable closure environments retain capture snapshots and invocation copying. Named fields and aggregate values retain the existing tagged representation. Rust source/runtime APIs under `native_runtime` are a provisional trusted compiler interface, without a stable foreign ABI. They do not accept arbitrary serialized documents as checked programs.

Source order is retained for argument/initializer evaluation, short circuiting, assignment index validation before RHS evaluation, ordered callbacks, match-arm tests and error propagation. Borrowed projection reads and length avoid charging copies of entire parent containers. The same arithmetic, bounds, UTF-8, fuel, depth, output, aggregate-value and logical-work controls apply. All three runners execute on a scoped worker with a 16 MiB host stack so Windows debug recursion reaches the logical depth guard; worker allocation failure reports E0321 with zero execution metrics. This reserves host stack capacity and is not source-level concurrency; runtime timing excludes worker startup/join. An aggregate 65,536 frame-slot quota is checked before allocation; like direct IR execution, full declared frames count even for inactive branches. It is a logical capacity bound, rather than an exact allocator-byte measurement.

Using-owned readers/writers retain all-exit cleanup, owner-only finalization, missing-finish diagnostics and primary-error preservation. Runs checkpoint resources so backstop cleanup only closes resources they acquired. Native execution is synchronous; asynchronous cancellation, custom cleanup, ownership transfer and process isolation retain their separate acceptance gates.

## Executable interface and evidence

The executable accepts `--metrics`, `--explicit-io`, `--allow-read ROOT`, `--allow-create ROOT`, `--json` and `--help`. Duplicate, unknown or missing-value options exit 2. Grants are absent by default, and explicit mode requires passed `std:fs` authority. Runtime errors exit 1; success exits 0. The executable accepts no source or IR input.

JSON execution/diagnostics revision 0.15 adds optional `native` observations with runtime ABI, live-slot limit and peak slots. Native runs include IO accounting and optional logical execution metrics, including failures. Timing covers runtime execution only; checking, emission, Cargo compilation, process startup and JSON output are outside that interval.

`tools/native_demo.py` builds every admitted example, focused control/type/capture/error/escaping programs and physical reader/writer cases. It compares output, exact diagnostics, logical metrics, IO/resource ledgers and file bytes with the AST runner. Release observations rotate AST, direct IR and native order after warmup and retain raw timings, environment, generated-source/executable hashes and sizes. There is no timing threshold and no universal fastest/most-secure claim. Shared value primitives mean these engines are independent control-flow oracles, rather than independent implementations of every primitive.

The authoritative source archive, logs and final gate status belong to `artifacts/verification/latest.json` and its run directory. [ADR 0024](DECISIONS/0024-rust-native-experiment.md) compares backend alternatives; [ACCEPTANCE.md](ACCEPTANCE.md) retains Wasm, native layout/FFI, cross-platform, comparative compile/memory/latency and adoption requirements.

Package 0.25 advances generated source to revision 0.2 and trusted runtime ABI 2. For operations emit native Rust `for` control flow over opaque owned iteration state. Each element passes the same source-site fuel/value charge before its immutable slot is initialized; all-exit block cleanup and enclosing using protocols remain in force. Older source/ABI revisions are not silently accepted by the build helper.
