# Owned writer finalization in ORIGIN 0.16

Package 0.29 adds [virtual writers](VIRTUAL_IO.md) under the common resource/finalization policy. They retain actual created/prefix/error state; virtual finish is memory-only rather than native OS sync. Normal cleanup and hard-termination observation limits remain distinct.

Status: implemented, reversible resource/error experiment. This extends [scoped readers](RESOURCES.md) with retained new-file writers, typed sync failures and explicit successful-path finalization. It does not settle general destructors, owned transfer, cancellation or a permanent memory/effect model. [ADR 0017](DECISIONS/0017-writer-finalization.md) compares the choices.

## Source API and ownership

```origin
import "std:fs" as fs;
import "std:result" as result;
fn emit(root: fs.CreateDir) -> result.Result<Int, fs.WriteError> {
    using file = fs.open_write_new(root, "report.txt") {
        fs.write_text(file, "ready\n")?;
        return result.ok(fs.finish(file)?);
    } else error {
        return result.err(error);
    }
}
```

The existing grammar now accepts compiler-owned read and write acquisition protocols. `resource WriteFile;` is a non-escaping leaf, distinct from `ReadFile` and copied directory authority. `WriteOpenResult` has `Opened {file: WriteFile}` and `Failed {error: WriteError}`. The error binding therefore includes creation/acknowledged-byte state even when acquisition fails. The underlying operation exclusively creates a new file; it never truncates an existing target.

| Function | Result | Meaning |
| --- | --- | --- |
| `open_write_new(root: CreateDir, path: Text)` | `WriteOpenResult` | Create and own one new native file in using |
| `write_text(file: WriteFile, text: Text)` | `Result<Int, WriteError>` | Borrow the writer and acknowledge UTF-8 bytes written by this call |
| `finish(file: WriteFile)` | `Result<Int, WriteError>` | Owner-only finalization; synchronize, close the native file and return total acknowledged bytes |

Write helpers use direct non-generic borrowed parameters and can return ordinary data/errors. Only the direct using-owned writer binding can call `fs.finish`; borrowed parameters, aliases, arbitrary expressions and unrelated resources are rejected with E0281. This rule is compiler-owned and appears as `resource_finalizer: true` on the immutable standard function. Safe source cannot directly call the private native finalizer or invalidate another scope's borrow.

Existing resource escape/container/return/generic restrictions apply to writers and both acquisition envelopes. Parameter borrowing shares the same cursor/state rather than copying a file. Native handles/tokens cannot be manufactured, printed or serialized through source.

## Finalization and abort are distinct

Successful fallthrough, ordinary return, break or continue must have attempted finalization while the writer was live. Otherwise the runtime closes it and reports E0280 at its using keyword. This is an enforced runtime obligation, not a static definite-finish analysis. The owner can use `fs.finish(file)?` with exactly matching WriteError, or explicitly map/handle that Result in its scope.

`finish` calls native file synchronization, drops the native file on success or failure and retains the resulting state until the owning scope releases its logical slot. Further writes or a second finish are rejected without reopening the file. A finish denied before execution by an exhausted budget or revoked authority has not finalized it; propagating that error safely aborts ownership.

A propagated Result error, primitive trap or explicit return of canonical `std:result.Result::Err` aborts an unfinished writer. Abort closes directly and runs no sync or user cleanup code, so a secondary finalization failure cannot replace the pending error. An arbitrary user enum is not inferred to be an error protocol: ordinary returns still require finish. No public source abort/custom-destructor protocol is introduced in this step.

A typed finish failure can be explicitly handled by source code, including a deliberate fallback return. Existing Result acknowledgement rules remain unchanged: binding an error value is not a global must-handle/consumption proof. The retained audit still records failure and never reclassifies it as successful finalization. Successful function output alone is not a durability proof.

## Bytes, failures and physical effects

Writes are immediate native calls, without an additional language buffering layer. `write_text` success counts bytes acknowledged by that call; `finish` success counts the writer's total. Every `WriteError {error, created, bytes}` for a known owned writer describes the whole created file and its total acknowledged prefix, including earlier chunks. File-event `transferred_bytes` remains the delta for that operation. Unknown/foreign tokens do not expose another host's creation state.

Preflight file/host-byte limits reject an excessive chunk before writing; a caller can recover with a smaller chunk. An actual partial/zero-write failure is retained as the writer's primary failure. A later finish closes it and returns that failure without invoking a sync that could replace the cause. Interrupted and short writes retain counted-write behavior. A sync failure can report created=true and the full byte count. Files remain after error, trap, missing finish or abort; there is no rollback or atomic publication guarantee.

The distinction between native File drop and handled synchronization errors is documented by Rust; ORIGIN uses explicit finalization to expose that distinction in its typed API. [Rust File API](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all). Counted writes follow the native Write contract and treat zero progress as failure. [Rust Write API](https://doc.rust-lang.org/std/io/trait.Write.html).

Directory-relative containment and explicit-mode ambient denial retain the [native filesystem](NATIVE_FILESYSTEM.md) and [authority](AUTHORITY.md) rules. Synchronization is not a guarantee of directory durability, transactional replacement, stable contents under external mutation, a process sandbox or bounded IO latency. Cross-platform/race and deployment evidence still require their own tests.

## Shared registry and cleanup

Readers and writers now share one registry, monotonic resource identities, run checkpoint and **32 owned resource slots**. The Rust host limit is renamed from `IoLimits.readers` to `IoLimits.resources`; it can be lowered to zero. A finished writer retains a logical slot until its using owner exits, even though its native file has already closed. The number of open native files cannot exceed the slot bound.

Open/write/finish attempts share the existing 256 file-operation budget, per-file 1 MiB limit and host 8 MiB write-byte limit. Directory authority attempts remain separately bounded. Implicit release is never vetoed by exhausted evaluation, file or authority budgets and executes no source cleanup code. A run checkpoint closes newly acquired temporary read/write resources in reverse identity order while preserving preexisting embedding-host resources. Resource events remain bounded at 512: each successful open consumes a file attempt and can release once.

Closing a revoked writer remains possible. Copies of trusted host borrow tokens neither duplicate ownership nor reset budgets. Native write/finish denial preserves the known writer's creation state and prefix count. Source cannot retain these non-escaping tokens after its owner exits.

## Reports and machine tooling

Resource events add `open_write` and `close_write`; every event has nullable `finalization`. Reader and open events use null. Writer close carries `{status, created, bytes, error}` with status `finished`, `failed` or `aborted`. Resource reports count finished/failed/aborted writers when their logical slots close. File events add `open_write`, `write_text` and `finish_write`; finalization transfers zero new text bytes. Existing shared sequences order authority, file and resource events, and labels remain audit identities rather than credentials.

Lifetime metadata adds `protocol: read|write` and `finalization: none|explicit_finish_before_success`, with exact corresponding resource/open/error types. Rename validates these protocol/obligation fields and finalizer flags. The closed host-effect universe adds eighth tag `resource_finish`; native create/chunk writes remain file_create, while implicit writer release is resource_close at `implicit:close_write`. These are conservative explanatory sites, not general effect types or complete success/durability proofs.

Package is 0.16.0: standalone semantic/inspection/rename families 0.13; project families 0.10; diagnostics/execution 0.12; effects 0.4. Syntax stays 0.11, recovery 0.7 and format 0.3 because this step extends the library/runtime protocol without new grammar. Old request revisions are rejected explicitly. Source-owned standard functions, readonly virtual definitions, owner-only hover, borrowed-finalizer rejection and versioned checked edits share the current compiler graph.

## Concrete evidence and next work

The [streaming writer example](../examples/writers/main.origin) opens a reader and writer, parses rows, writes normalized values incrementally, appends a sum and explicitly finishes. An invalid later row retains only the acknowledged prefix and closes both resources while preserving the row error. Run `origin project-run examples/writers/main.origin --explicit-io --allow-read DATA --allow-create OUTPUT --json` with `DATA/inbox/input.txt` and existing `OUTPUT/outbox`. `python -X utf8 tools/writers_demo.py` checks 64 host-result file oracles, partial/missing-finish/trap outcomes, shared lifetime/byte counters, metadata and actual Unicode CLI/LSP edits with identical traces.

Rust tests inject short/interrupted/zero/partial writes and sync errors around real native files through a private test-only sink. They check actual prefixes, closed resources, primary-error priority and sync-call counts, including no sync during trap abort. The fault hook is absent from release APIs; ordinary CLI tests do not pretend a real disk sync fault was induced. Other regressions cover limits, wrong/closed/revoked authority, shared identities/capacity, owner-only finish, missing-finish loop/return exits, canonical error abort, metadata and checked rename. Manifest-bound full-gate evidence is in [PROGRESS.md](PROGRESS.md) and `artifacts/verification/latest.json`.

General owned transfer, generic borrow/capture constraints, explicit recoverable abort/custom close protocols, user destructors, asynchronous cancellation, transaction/rename publication, native/FFI lifetime integration and measured performance/security portability remain full-goal work packages. This experiment establishes concrete dirty-resource obligations without silently choosing those permanent semantics.
