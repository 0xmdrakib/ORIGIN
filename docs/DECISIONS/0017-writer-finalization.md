# ADR 0017: explicit writer finalization and primary-error-preserving release

Status: provisional, implemented in 0.16. Permanent ownership/effect/error/cleanup decisions still follow founding section 26.

A retained writer differs from the 0.15 reader: acknowledged bytes and synchronization can fail, and implicit drop cannot honestly imply successful publication. Use the same streaming file task to compare explicit and implicit finalization with visible partial effects.

| Alternative | Benefit | Cost / boundary |
| --- | --- | --- |
| Sync implicitly on every scope exit | Convenient short source | Must define how close errors interact with arbitrary returns, Result errors, traps and exhausted evaluation |
| Ignore dirty-close errors | Simple cleanup implementation | Can hide failure behind a successful program result |
| Explicit typed finish plus unconditional abort release | Owner handles sync errors; failure exits preserve primary causes and close resources | Needs a success-path finish obligation and clear partial-file semantics |
| Transactional staging/rename or general effectful destructors | Richer publication and cleanup composition | Requires separate directory durability, rollback, close-error aggregation, capture and cancellation rules |

Select explicit `fs.finish` on the direct using-owned writer, with borrowed helpers allowed to write but not finalize. Runtime E0280 prevents an ordinary success path from silently abandoning an unfinalized writer; E0281 rejects borrowed finalization. Canonical Result Err and trapped/propagated failures abort without sync, preserving the pending cause. Typed finalization failure remains handleable under existing Result rules, not a new global consumption proof.

The native distinction matters: Rust documents that File drop ignores close errors and exposes sync_all for handled synchronization. ORIGIN surfaces the typed operation rather than treating destructor release as success. [Rust File reference](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all).

Unify read/write ownership in one bounded registry and identity space. Finalization closes the native file but retains a logical owner slot until release; scope summaries preserve finished/failed/aborted state and total acknowledged bytes. Partial write failure wins over a later configured sync failure. Existing exclusive directory-relative create, explicit-mode ambient denial and physical-effect retention remain in force.

Tests use private test-only fault sinks around real files to verify short/interrupted/zero/partial write behavior, sync failure, priority and no sync during trap abort. The independent real-file/CLI/LSP client verifies streamed output/prefixes, balanced lifetimes, source obligations and renamed traces. Exact rules, versions and limitations are in [WRITERS.md](../WRITERS.md).

This leaves explicit recoverable abort, custom resource protocols, owned/generic transfer, user destructors, asynchronous cancellation, transactional publication and performance/platform/security review as concrete next evidence packages. Reversible code and tests supply owner-review material; they do not imply permanent approval or redefine full-language completion.
