# Checked project edits on disk

Status: 0.26 experimental integration. The exact finalized full-gate report and source archive establish the actual verification status; an earlier 0.25 report covers its own archived sources. [ADR 0027](DECISIONS/0027-journaled-project-edits.md) compares the transaction alternatives. The full twenty-package goal and acceptance criteria remain unchanged.

`project-rename` prepares a checked in-memory preview. The separate disk layer applies that exact rename to existing source files, coordinates cooperating compiler readers, and retains enough information to inspect and recover interrupted writes. It does not accept arbitrary patches or executable serialized compiler state.

## Review and apply

Inspect and prepare the project with the usual source-bound commands. An apply request contains:

```json
{
  "schema_version": "origin.project-apply/0.1",
  "compiler_version": "0.26.0",
  "entry": "main.origin",
  "expected_sources": { "main.origin": "let answer = 42; print(answer);" },
  "symbol_id": "main.origin#s4",
  "new_name": "result",
  "reviewed_sources": { "main.origin": "let result = 42; print(result);" }
}
```

The example shows the 0.26 request shape. To prepare a request from a source location, use [`origin project-rename-plan`](PROJECT_WORKFLOW.md). Clients that construct requests themselves must use the actual binary's `--version` package version and collect symbol IDs and both complete source maps from current inspection/rename results. IDs are snapshot-local. Preserve compiler-owned `std:` entries exactly in both maps; they participate in validation but are never written to disk.

```powershell
origin project-apply ROOT apply.json --json
```

`ROOT` is the explicit existing project directory; `entry` and file-map keys are normalized relative module paths. The command recompiles `expected_sources`, recomputes the requested checked rename, and requires its entire result to equal `reviewed_sources`. It also reads every expected disk source under file locks and requires exact equality with the reviewed base. A dependency change rejects the whole request. Apply never creates, deletes or moves a source file. A valid same-name request is a no-op.

Success returns `origin.project-apply-result/0.1`, including the entry, action, sorted changed-file list, resulting source map and `pending_cleanup`. `coordination` is `project_lease_and_file_locks`; `durability` is `file_sync_only`. Success JSON is emitted even without `--json`. The flag selects structured diagnostics on failure, following the normal CLI convention. If `pending_cleanup` is true, the source result is recorded but the retained control directory must be inspected/recovered before a cooperating disk loader will accept it.

## Writes and retained journal

The writer acquires an exclusive lease on the persistent, empty `.origin-edit.lock` file and exclusive locks on all reached disk source files before changing any bytes. It also guards other coordinator roots in actual source ancestors: existing leases are held shared, absent coordinators are watched, and other pending transactions reject apply/recovery. Only the operation's own exclusive root is excluded from that guard. This prevents overlapping parent/child project roots from applying over a crashed transaction. Changed files require read/write access; unchanged dependencies are read without writing their contents. Windows source handles additionally deny sharing while held. All lock attempts return promptly on contention.

Before any source write, the writer creates `.origin-edit/`, restricts its access, then writes and synchronizes a `prepared` journal containing the exact request, preimages and reviewed postimages. Journal publication writes/synchronizes `journal.next` and renames it to `journal.json`. Source files are updated in place through their retained handles and synchronized individually. This retains the existing file objects, ownership and ACLs rather than replacing them; ordinary content length and modification metadata change.

After all writes, a synchronized `committed` journal records the new source state. Successful rollback records `restored`. Cleanup removes only the recognized regular files `journal.next` and `journal.json`, closes the directory handle, then removes the empty control directory. Unexpected files, links or reparse points prevent cleanup. There is no recursive deletion. `.origin-edit.lock` remains after success: deleting a coordinator can allow processes to lock different file objects under the same name.

Ordinary write or trusted observation-hook failures trigger an attempted rollback while source locks are retained. The original failure remains the reported cause. Process termination can interrupt truncation or a chunk write, so a pending source may be partial or invalid UTF-8; normal source loading refuses that pending transaction. Recovery is an explicit inspected operation.

## Inspect and recover

```powershell
origin project-edit-inspect ROOT --json
origin project-edit-recover ROOT recovery.json --json
```

Inspection returns `origin.edit-inspection/0.1` with the journal, exact current disk bytes encoded as lowercase hex, and a `suggested_recovery` request. Save/review that request as `recovery.json`. A prepared or restored journal suggests `rollback`; a committed journal suggests `complete`. Either explicit action can be selected when a valid journal exists.

`origin.edit-recovery/0.1` includes `action`, `expected_journal` and `expected_current_hex`. Recovery reacquires the locks, validates/recompiles the journal's source-authoritative request, and compares both the journal and every observed file's raw bytes with the supplied inspection. A file changed after inspection rejects recovery before a write. Obtain a fresh inspection and review that actual state before deciding again.

`rollback` restores exact preimages; `complete` writes the checked reviewed postimages. Both write only files changed by the original rename. Unchanged dependencies must still equal their original base, including after a fresh inspection: recovery rejects an independently edited dependency rather than replacing it or reporting the old graph as current. Recovery can repair an interrupted non-UTF-8 changed file. The journal alone does not authorize silently overwriting a later edit. Successful recovery returns `origin.edit-recovery-result/0.1`, whose `result` is an apply-result report. If a control directory has no published journal, the only action is `discard_preparation` with an empty byte map and a null expected journal. It removes recognized control residue without writing source; its result is null. Such residue can follow interrupted preparation or interrupted final cleanup, so absence of a journal never proves which source state is present.

Do not delete the journal to bypass source-loader refusal. Unknown or malformed journal/control state requires diagnosis; it must not be converted into guessed source replacements.

## Cooperating source snapshots

Disk-backed project compilation, editor overlay graph loading, test-source preparation and standalone source reads use the same reader coordination. A snapshot holds shared locks on the actual disk files until every reached input has been captured. Existing coordinator leases in source-directory ancestors are held shared. Missing coordinators are watched: if one appears during the read, the snapshot is rejected and must be retried. Readers check regular-file metadata before and after opening; Unix opens also use `O_NONBLOCK` so a FIFO source cannot hang the ordinary source-open path.

Readers also refuse pending or inaccessible `.origin-edit` control paths in the actual source ancestors. Checking reached source directories covers nested project roots as well as the declared root. In-memory source compilation remains available for checking the journal's before/after images without loading partial disk state. Test execution continues from its already frozen input after preparation completes.

These controls prevent a cooperating compiler reader from accepting a transaction's partially written graph. They do not freeze all activity on the filesystem. A noncooperating program on an advisory-lock host can still mutate sources. Rust documents platform-dependent interactions between file locks and ordinary reads/writes; the implementation uses nonblocking shared/exclusive locks rather than assuming every writer participates. See the [Rust File locking contract](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock).

## Authority, privacy and capacity

The host-supplied root is opened as a native directory capability. Source paths must remain normalized relative module paths, with regular files and ordinary directory components. Symlinks and Windows reparse components are rejected by the edit layer. A changed file with multiple hard links is rejected so the in-place write cannot intentionally follow an existing alias outside the reviewed file set. These checks are development-tool boundaries; they do not establish race-free isolation from a hostile noncooperating filesystem actor.

Journal preimages may contain private source. On Unix the control directory is created/restricted to mode `0700`, and journal files are created with mode `0600`. On Windows the directory receives a protected DACL granting the object owner and Local System inherited full access before any journal contents are written. Failure to establish that restriction stops preparation before source writes. Native permission calls are confined to a small adapter using the directory handle; see Microsoft's [SetSecurityInfo contract](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-setsecurityinfo) and [security descriptor string format](https://learn.microsoft.com/en-us/windows/win32/secauthz/security-descriptor-string-format). This access policy depends on the filesystem/OS; it is not encryption against the owner, administrators or the operating system.

| Input | Maximum |
| --- | --- |
| CLI apply/recovery request or journal JSON | 64 MiB |
| Each source map | 64 entries, 4 MiB of source values |
| Individual source | 1 MiB |
| Source-map key | 1,024 bytes, additionally subject to normalized-path checks |
| Recovery raw-hex map | 64 entries, 8 MiB total, 2 MiB per value |

Maps reject duplicate keys, excess entries/bytes and unknown structured fields. Ordinary compiler token/type/analysis/source-graph limits still apply. Request parsing is bounded wire input, not a constant-memory guarantee: JSON escapes and one currently decoded value can require additional allocation.

| Diagnostic | Meaning |
| --- | --- |
| E0820 | Busy/unavailable source or project lease, pending edit, or coordinator changed during a source snapshot |
| E0821 | Invalid request/version/path/capacity or unsupported source-file alias |
| E0822 | Disk base is stale or reviewed sources differ from the checked rename |
| E0823 | Missing, malformed or unexpected journal/control state |
| E0824 | Transaction filesystem operation or trusted observation failure |
| E0825 | Recovery inspection is stale or action does not match the retained state |

Earlier compiler/name/type errors can also reject a request during source validation. Error codes identify the failing boundary; callers must inspect the diagnostic instead of treating every error as a safe retry.

## Evidence and remaining boundaries

The 35-stage verification plan exercises real CLI apply, stale-base/reviewed-result rejection, source ACL preservation, live reader/writer contention, nested-root pending refusal, process termination at Prepared/truncate/chunk/sync/Committed/Restored, a chunk ending inside UTF-8, rollback/complete recovery, post-inspection edits and malformed/control-capacity inputs. Actual request/result/journal samples join the contract audit. Windows ACL/SID integration inspects the journal restriction and unchanged source ACL; Windows hard-link creation is denied by this host and its integration remains explicitly ignored, alongside two historical junction integrations. Unix conditional locking, FIFO, mode and alias paths require Unix execution. The exact finalized report/source archive identifies the executed/ignored cases and verification status; a plan or conditional test alone is not a pass.

`file_sync_only` reports the implemented durability boundary: files are synchronized, but no portable directory-sync/power-loss guarantee is claimed. A write across multiple source files is not one atomic OS transaction for arbitrary external readers. There is no authenticated journal, process sandbox, general patch language, editor-buffer conflict merge, cancellation service or universal network-filesystem lock guarantee. Shared/team directory policies and stronger crash/durability designs remain separate compared experiments. This layer advances reliable agent edits without choosing a permanent language memory, concurrency or package policy.
