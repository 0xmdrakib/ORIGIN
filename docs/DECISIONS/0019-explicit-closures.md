# 0019: Explicit immutable capture snapshots

Status: provisional reversible experiment, package 0.18. The production memory model, borrowed/mutable captures, native representation and effect constraints remain owner decisions under founding section 26.

Problem: typed named references enable reusable algorithms but require separate top-level functions and explicit parameter plumbing for local transformations. A capturing form must preserve source clarity, resource ownership, effect coverage, reliable edits and bounded execution.

| Alternative | Benefit | Required tradeoff/work |
| --- | --- | --- |
| Explicit capture list with immutable copied values | Visible environment boundary; deterministic snapshots; aligns with copied aggregates and direct source identity | Copy/work costs; updates require a new local var/environment |
| Implicit immutable capture | Shorter common expressions | Less visible dependencies; needs an exact free-variable policy and edit effects |
| Shared mutable capture | Stateful local callbacks | Aliasing, recursive environments, lifetime/cycle handling and concurrency rules |
| Owned/borrowed capture | Resource-aware transfer and fewer copies | Lifetime/escape/transfer/async cleanup constraints and an approved broader ownership model |

Implement `fn [values](value: Int) -> Int { body }` with immutable snapshots first. Named Fn values retain their existing type/invocation rules. Keep the full borrowed/mutable/optimized closure goals in the execution plan. No fallback Any, implicit resource escape or entry-bootstrap delegation is permitted. Explicit opaque authority capture preserves the native host policy and budgets.

Capture metadata records source IDs, types, ranges and copy mode. Body references retain original binding identity for reliable source rename; they carry closure ownership and capture-read roles. Anonymous code has its own source declaration/node. Extend the conservative indirect-call union to all closure code IDs, retaining a shared graph hub. This knowingly sacrifices effect precision to cover generic factories, forwarding, containers and multiple runtime environments soundly within the supported source subset.

The interpreter borrows bodies instead of copying ASTs per environment. Private immutable shared environments cache weight/depth and copy values into each invocation frame. Preflight size/depth checks and cumulative work/fuel limits apply; this implementation is not a native ABI/allocation decision or benchmark. Existing named-call and ordinary-nesting stack regressions remain unchanged. Independent snapshot/order oracles, source editing/LSP consumers and real resource cleanup tests are acceptance evidence. Exact semantics and limits are in [CLOSURES.md](../CLOSURES.md).
