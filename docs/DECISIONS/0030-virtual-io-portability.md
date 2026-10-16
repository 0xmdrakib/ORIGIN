# 0030 — Bounded virtual IO and native portability boundary

Status: provisional 0.29 engineering integration, 2026-10-15. Current verification belongs to the exact finalized report/source archive. No Wasm/browser execution or permanent language/backend/resource policy selected.

The current checked AST/direct IR/compiled Rust paths share logical values, authority and owned-resource policy, but the concrete native IoHost and unconditional dependency graph prevent portable use. The retained Wasm library probe failed at errno before a guest entry could run. A useful next experiment must retain the full source/IR semantics and actual file task rather than build a separate scalar demonstration.

| Adapter | What it supplies | Costs and limits |
| --- | --- | --- |
| Bounded memory directories | Deterministic supplied file data, explicit read/create scopes, portable synchronous resources and inspectable effects | Host-owned memory only; capacity, identity, cursor, collision and cancellation rules require tests; finish is not OS/browser persistence |
| Native directory handles | Existing physical-file behavior, pinned scoped roots and actual sync outcomes | OS dependencies, external mutation and platform/race limits; not a process sandbox or portable browser API |
| WASI adapter | A possible runtime/preopen boundary for an eventual Wasm host | Additional target/runtime/import/version and dependency obligations; preopens do not automatically establish this language's authority/budget/resource rules or a browser deployment |
| Browser filesystem adapter | Potential explicit user-selected files and persistence | Async permission/lifecycle APIs and failure/cancellation obligations differ from the current synchronous memory/native task; not implemented in this phase |

Implement the reversible memory-volume backend under the common IoHost/resources policy, retain native-host as the default, and isolate native-only dependencies behind an optional build boundary. Report `virtual_directories` separately from `directory_handles`. Use explicit strict host configuration, never capability values deserialized from user data. Preserve shared quotas/revocation, source errors/costs and all normal resource exits. Keep memory-only finish and actual created/prefix/finalization fields visible.

Portable library compilation, caller-thread startup, a provisional target clock import and checked index conversions are foundations, not an exported guest implementation. Rust AOT Wasm can reuse current compiled Rust control flow; direct Wasm emission would require a broader value/call/allocation/resource mapping; JS lowering would need exact Int64 arithmetic and runtime equivalence. This phase does not choose among those as a permanent backend.

Validate the same nontrivial checked file programs across virtual/native hosts and all current runners, plus malformed configuration, stale/wrong authority, bounds, cleanup and report consumers. Keep old archived execution/diagnostics documents under their original versions. No performance ratio or universal security claim follows from using memory IO.

Hard termination can prevent destructors and final-ledger delivery. A future guest supervisor must revoke session generations, reject late results, discard disposable resources and label incomplete observations honestly. It cannot claim final cleanup events, native sync, browser persistence or atomic external effects without a separate implemented protocol and evidence.

Founding section 26 authorizes this isolated reversible adapter. Permanent memory, ownership/resource transfer, effect/error policy, authoritative representation, backend and frontend models still require alternatives, evidence and owner decisions. Full-current-IR Wasm/browser, the entire typed frontend ambition and all twenty work packages remain attached to [the execution plan](../EXECUTION_PLAN.md).
