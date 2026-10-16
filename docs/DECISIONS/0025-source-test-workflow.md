# 0025 — Bounded source test workflow

Status: experimental implementation, 2026-10-14. No permanent package, annotation, assertion or initialization model selected.

Developers can already express expectations with checked functions/scripts and `assert`, but shell-by-shell execution lacks a coherent test discovery/result interface. Human and agent users need exact tested inputs, deterministic case identities, visible failures/skips and normal resource limits across a project.

| Approach | Benefit | Boundary |
| --- | --- | --- |
| Ordinary `*.test.origin` entry scripts | Reuses checked semantics, source IDs, existing assertions, effects and cleanup; no syntax/type policy commitment | Current granularity is one case per file; reusable helpers are normal imported functions |
| Named source test declarations/attributes | Fine-grained discovery, per-test metadata and integrated navigation | New grammar/identity/initialization/authority rules and migration policy need comparison |
| External host-only test scripts | Uses existing tools and arbitrary target control | Language users would need a separate host-language assertion/harness interface |
| Subprocess/native test orchestration | Stronger process separation and compiled-target testing | Compiler/toolchain packaging, cancellation, grant transport, build caching and isolation rules require their own implementation |

Implement the ordinary-script workflow beside the existing compiler APIs. Discover bounded portable relative test paths, compile/freeze each reachable source/read failure before effects and execute each case from the shared immutable cache. Recompile per case rather than retaining many full compiler models. Include exact source snapshots and versioned outcomes. Empty discovery and capacity stops must never look green.

Each execution uses fresh authority issuers, ledgers, budgets and resources while retaining configured directory handles. Explicitly supplied filesystem roots are shared state, not rolled back fixtures. Preserve all existing type/runtime/IO limits and cleanup behavior. Bound aggregate sources and serialized traces; reserve capacity before a case starts. Disclose bounded diagnostic preview truncation. Compare AST/direct IR/reference results and actual file/resource effects through independent consumers.

This is reversible tooling under founding section 26. It does not select a permanent test-declaration system, package identity/visibility, effect or concurrency model. Native compilation, test generators, source-level declarations, debugger support and stronger process/filesystem isolation retain their own full acceptance requirements. Junction creation denied by the managed host must remain an explicit ignored integration, rather than a fabricated pass.
