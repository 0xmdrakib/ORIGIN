# ORIGIN 0.32.0 maintenance checkpoint

Development is on hold as of 30 November 2026. This checkpoint preserves an experimental language prototype with a compiler, runtime, language server, examples and research notes. [Capabilities](CAPABILITIES.md) describes the supported behavior and [acceptance criteria](ACCEPTANCE.md) record what remains before a general release.

## Run a program

From the repository root, with Rustup and a platform linker installed, run:

```sh
rustup toolchain install 1.94.1 --profile minimal
cargo +1.94.1 run --locked --bin origin -- run examples/hello.origin
cargo +1.94.1 test --locked
```

The example prints `Hello from ORIGIN`, `42` and `true` on separate lines. Add `--ir-vm` to the example command to try the typed IR engine. See [tooling](TOOLING.md) for check, formatting and inspection commands.

## Verification and evidence

The [GitHub workflow](../.github/workflows/verify.yml) runs compiler and tooling checks on a single Ubuntu runner. It uploads no artifacts and uses no persistent dependency cache. The [full local gate](QUALITY.md) adds release builds, generated native/Wasm conformance and benchmarks, with reports under the ignored `artifacts/verification/` directory. Install the pinned toolchain components and prepare the browser comparison dependencies before running that gate on a fresh machine.

On 16 October 2026, the [full Windows and Ubuntu gate](https://github.com/0xmdrakib/ORIGIN/actions/runs/38899525270) passed at `3298e3d`. On 17 October, [the reduced Ubuntu workflow](https://github.com/0xmdrakib/ORIGIN/actions/runs/39030253385) passed at `16a7b14` in 95 seconds, including 556 Rust tests, 191 Python tests, 116 Node tests, Clippy and the portable Wasm library check. These are recorded results for those commits. Historical local artifact paths in the engineering notes identify where evidence was generated. Git carries the source, tests and lockfiles needed to reproduce the checks.

## Pick up the work again

1. Start from the `v0.32.0` checkpoint and run the example and regression checks above.
2. The next language experiment was packed `Bytes` for `0.33`. The isolated preview was never merged and its working files were absent at this handoff. Recover and verify any existing backup before using it. If there is no backup, take the next change from the tracked [roadmap](ROADMAP.md) and [value representation notes](VALUE_REPRESENTATION.md).
3. Use the [acceptance criteria](ACCEPTANCE.md) when choosing the next milestone. Package management, a broader standard library, structured concurrency, debugger support and production validation are still ahead.
