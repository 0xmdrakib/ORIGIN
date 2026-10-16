# 0024 — Reversible Rust-source native target

Status: experimental implementation, 2026-10-14. No permanent ABI, memory model or backend selection.

The checked structured IR already resolves types, calls, slots, captures and resource protocols. A direct evaluator supplied a control-flow oracle, but executing IR operations does not establish native compilation. The next useful evidence is an actual executable whose control flow is compiled, while preserving checked-source behavior and the resource/value kernel.

## Alternatives

| Candidate | Useful properties | Cost and unresolved boundary |
| --- | --- | --- |
| Rust source plus the existing pinned runtime | Available toolchain, reviewable output, native branch/loop/function code, existing bounded values/IO, offline reproducible dependency selection | Extra host compile/link step; tagged aggregates and many generated helper functions; Rust-version coupling; no stable FFI/layout |
| LLVM-based direct lowering | Broad targets, optimization and mature interop facilities | Additional compiler dependency/integration; explicit representations, debug maps, runtime ABI and build distribution needed |
| Cranelift-based direct lowering | Potentially smaller integration and fast code generation | Target/optimization coverage and runtime ABI/layout need direct comparison and implementation |
| Wasm target | Portable browser/runtime output and explicit host imports | Browser/host ABI, values, resource authority and runtime limits require separate mapping; native systems/FFI requirements remain |
| Continue structured IR evaluation | Useful independent execution/control oracle and small implementation | Does not compile source control flow to a machine target |

Implement the Rust-source experiment alongside AST and direct IR runners. Every current IR operation lowers to typed Rust helpers/static bodies, with actual Rust control flow for branches and loops. The executable does not carry an AST/IR operation dispatcher as fallback. Keep current tagged values, canonical results, closure snapshots, metering, host directory capabilities and all-exit resource cleanup. Generic bodies remain runtime-erased; this is not a commitment against later specialization.

Bound generated source incrementally. Use numeric generated identifiers and Rust literal escaping for every source-derived string. Preserve evaluation/error order and byte source maps. Build with `--offline --locked` against the existing pinned dependency graph and retain source/executable hashes. The provisional trusted `native_runtime` API is not a stable foreign ABI or an executable JSON interface.

Acceptance for this experiment includes deterministic emission and capacity boundaries; actual builds/runs for all admitted examples and focused generic/closure/projection/short-circuit/overflow/depth/fuel/escaping cases; physical IO/cleanup equivalence on successful, returned-error, propagated-error and trapped paths; and alternating release observations without a speed threshold. The full gate archives the exact compiler/runtime/client source used.

Founding section 26 requires an owner decision before hardening fundamental choices. This isolated target is reversible and changes no permanent memory/type/effect/FFI policy. Its evidence can inform a later LLVM/Cranelift/Wasm comparison; broad performance, cross-platform and production security claims require the wider acceptance gates.
