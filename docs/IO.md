# Experimental file IO in package 0.9

Package 0.29 adds [bounded memory directories](VIRTUAL_IO.md) under the same source API and shared host policy. Native physical-file statements below describe that backend; virtual finish is memory-only and reports its distinct boundary. Current integration status comes from its exact gate.

Status: implemented, reversible synchronous interpreter experiment. It adds useful UTF-8 file processing with explicit host grants and ordinary enum results. It does not settle ORIGIN's permanent effects, capabilities, resource ownership, error propagation or FFI model. See [ADR 0009](DECISIONS/0009-host-io.md) and the wider [acceptance gates](ACCEPTANCE.md).

## Source API

```origin
import "std:io" as io;
match io.read_text("numbers.txt") {
    io.ReadResult::Ok { text: input } => { print(input); }
    io.ReadResult::Err { error: error } => { print(error); }
}
```

`std:io` resolves to [actual bundled ORIGIN source](../compiler/stdlib/io.origin), with normal function signatures, nominal enums, variant fields and source spans. It is captured once in the project graph, under module key `std:io`. Only project compilation supports imports. No file named `std:io` is read from disk.

| Function | Return type | Behavior |
| --- | --- | --- |
| `read_text(path: Text)` | `io.ReadResult` | Read one regular file, validate UTF-8, retain its exact text including line endings |
| `write_text_new(path: Text, text: Text)` | `io.WriteResult` | Exclusively create a new file, write UTF-8 bytes and request file synchronization |

`ReadResult` has `Ok { text: Text }` and `Err { error: Error }`. `WriteResult` has `Ok { bytes: Int }` and `Err { error: Error, created: Bool, bytes: Int }`. Counts measure UTF-8 bytes, not Unicode scalars. Write failure reports whether exclusive creation succeeded and the number of bytes acknowledged by successful writes before failure. A sync failure can therefore return `created=true` with the full byte count. Files may remain after failure. The result and host ledger expose this state; they do not imply rollback or durable publication.

```origin
match io.write_text_new("report.txt", "ready\n") {
    io.WriteResult::Ok { bytes: n } => { print(n); }
    io.WriteResult::Err { error: e, created: c, bytes: n } => {
        print(e);
        print(c);
        print(n);
    }
}
```

All pattern fields must be present; use `_` to discard an unwanted payload. Results may currently be ignored. Legacy IO results have no must-handle rule. Canonical generic Result/? was added separately in 0.12; exception capture, automatic cleanup and general effect types remain separate. Package 0.10 separately provides a conservative closed host-effect query. Runtime traps still terminate; file operations completed earlier remain observable. Handles are local to host calls and are closed by Rust's scope rules; ORIGIN programs receive values rather than file handles.

## Authority and launch

Ordinary execution denies both operations by default. The project source root does not grant data access. CLI grants independently choose an existing read directory and an existing create directory:

```powershell
target/debug/origin.exe project-run examples/errors/file_main.origin --allow-read C:/data/input --allow-create C:/data/output --json
```

Create both directories first and put `numbers.txt` in the read directory. ORIGIN paths resolve inside the relevant grant, independently of the source file directory or shell working directory. The CLI accepts at most one of each grant, only for `project-run`, with `--json` last. Package 0.13 also accepts one `--explicit-io` flag; it denies both ambient operations even when roots are granted. Invalid/duplicate flags are usage errors (exit 2); invalid grant roots use E0902 (exit 1). OS permissions still apply. Importing or checking `std:io` performs no data IO and grants no authority.

Embedding hosts use `IoHost::new(read_root, create_root)` and `ProjectCompilation::run_with_io(&mut host)`. `run()` uses a deny-all host. `IoHost::with_limits` can lower the default bounds. Reusing the same host continues its counters, limits and report across executions. Authority is attached to this execution as a whole; functions cannot receive narrower grants as language values yet.

## Paths and error values

Paths must be relative, forward-slash-separated UTF-8, at most 4096 bytes and 128 components. Components must be nonempty, at most 255 bytes, and may contain Unicode. Dot/parent components, trailing dots/spaces, controls, backslashes, colon and `< > " | ? *` are rejected. Windows device basenames such as `NUL`, `CON`, `COM1`, `LPT³` and their extensions are rejected on every host. This portable subset avoids drive paths and alternate data stream syntax; it is narrower than either OS's full filesystem vocabulary. The restrictions reflect [Microsoft's filename rules](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file).

Reads canonicalize the target, require containment in the canonical read root and check regular-file metadata before and after opening. Existing in-root symbolic links can resolve to in-root files. Writes canonicalize an existing parent inside the create root and use exclusive final-file creation. They do not create directories. A final existing file or dangling symbolic link is not overwritten. Rust documents the atomic exclusive-create check in [OpenOptions::create_new](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html); this does not make writing all contents atomic.

| `io.Error` variant | Meaning in this experiment |
| --- | --- |
| `AuthorityDenied` | Missing relevant grant, or a canonical target/parent outside it |
| `InvalidPath` | Unsupported path spelling or a non-regular read target/invalid parent |
| `NotFound` | Missing target or parent |
| `AlreadyExists` | OS reports that exclusive creation found an existing entry |
| `PermissionDenied` | OS access refusal |
| `InvalidUtf8` | Read bytes are not valid UTF-8 |
| `TooLarge` | File/text exceeds the per-file bound |
| `LimitReached` | Operation or total byte budget exhausted |
| `System { code: Int }` | Other OS error, raw OS code or `-1` if absent |

Error classification follows [Rust ErrorKind](https://doc.rust-lang.org/std/io/enum.ErrorKind.html). OS outcomes differ: creating over an existing directory may report PermissionDenied on Windows or AlreadyExists elsewhere. `System` codes are platform-specific. Error ordering is operation limit, relevant authority, path validation, then operation-specific checks. These are recoverable values, so a program that handles a denial can exit successfully. The CLI's process status reports program execution, rather than whether every IO result was Ok.

## Bounds and effect report

| Bound per host | Default and maximum |
| --- | --- |
| Recorded operation attempts | 256 |
| One file/text | 1 MiB |
| Total read bytes | 8 MiB, with at most one extra lookahead byte |
| Total acknowledged write bytes | 8 MiB |

Denied and failed operations consume operation attempts. After the event limit, calls return LimitReached without growing the event array; `unrecorded_limit_rejections` counts these attempts. Each retained path is a Unicode-safe prefix of at most 4096 bytes, with full byte length and truncation flag. Read accounting includes invalid UTF-8 and bytes read before an IO error. A one-byte probe detects a file growing beyond a bound rather than returning a silently truncated success; it is counted and can exceed the total read budget by one byte. Exhausted read budgets reject even empty-file reads; an empty write can create a file when its byte budget is exhausted but operation budget remains. Size/budget failures checked before exclusive creation leave no new file.

Successful `project-run --json` returns `origin.execution/0.8` with `output` and `io`. Failed project execution returns `origin.diagnostics/0.8` with diagnostics and the same report, including effects before the trap. Early compilation/grant failures have an empty report. The report contains attempted operations, total read/write bytes, omitted limit rejections and ordered events. Each event has operation, requested relative path, path length/truncation, typed outcome, transferred bytes and creation state. Grant root paths and file contents are not logged. Requested filenames can themselves contain sensitive information.

Human execution reports created files to stderr, including creations preceding a later trap. Buffered `print` output is still discarded on a runtime diagnostic. Physical writes are not buffered with stdout. A later allocation/value-work trap can occur while constructing an IO result after its operation already happened; the host retains the event. Reports account for observed host calls, not external concurrent changes or crash recovery.

## Tooling and verification scope

Inspection marks the bundle `source_kind: "bundled_standard_library"`, `read_only: true`; ordinary source modules use `"file"`, `false`. These describe compiler ownership, not disk existence or OS permissions. Rename snapshots include exact bundled source. A user declaration rename preserves it; attempts to rename bundled declarations or override bundled text are rejected. Clients must not treat the `std:io` key as a disk output path.

LSP definition/reference queries use `origin-stdlib:/io.origin`. The experimental `origin/virtualDocument` request returns its exact read-only source; an editor needs a content provider for that URI. Library buffer opens, renames and formatting mutations are rejected. See [EDITOR.md](EDITOR.md).

[The real-file example](../examples/errors/file_main.origin) reads rows, runs the ORIGIN-written recoverable number parser and creates a report. `python -X utf8 tools/io_demo.py` uses separate temporary input/output roots under ignored artifacts, compares totals with an independent Python oracle, checks default denial, preserves an existing report, and confirms physical effects/reporting before an assertion trap. Rust tests additionally cover 64 generated batches, Unicode, nominal results across modules, budgets, errors and CLI behavior. A controlled writer unit test injects interruption/partial failure; it does not simulate a real disk-full or sync failure. Unix symlink integration is prepared but has not run on this Windows host. See [PROGRESS.md](PROGRESS.md) for actual gate results.

## Deliberate limitations

Canonicalize/check/open is vulnerable to concurrent filesystem replacement races. Reads are not atomic snapshots, writes can be partial, and file sync does not promise directory durability or crash recovery; [File::sync_all](https://doc.rust-lang.org/std/fs/struct.File.html) describes the underlying operation. Hard links, network filesystems and changing mount/reparse state complicate isolation. Use trusted, managed data roots for this experiment. It is not an OS sandbox for hostile code.

IO is synchronous and can block in the operating system beyond interpreter fuel limits. There is no streaming, directory listing, overwrite/delete/rename, network IO, binary IO, clock, environment access, cancellation, timeout, per-function capabilities or general effect type system. These remain explicit research and implementation work.

Package 0.10's [host-effect query](EFFECTS.md) statically summarizes possible buffered-output/read/create attempts through resolved helpers and cycles. It is conservative across branches, does not compute paths or transfer counts, and grants no authority. Use it together with explicit root selection and the dynamic IO ledger; it does not repair the filesystem race/resource/cancellation limits above.

Package 0.12 adds compiler-owned `std:result`, postfix propagation, bare-result acknowledgement and typed operator tooling; current revisions and exact rules are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). Legacy IO enums and their authority/physical-effect semantics remain compatible.

## Passed authority in package 0.13

`std:fs` supplies opaque read/create roots and descendant scopes with canonical Result values and full partial-write errors. Explicit mode disables this document's ambient operations; compatibility mode retains them. Host generations/revocation, shared limits, authority/file event ordering and source restrictions are specified in [AUTHORITY.md](AUTHORITY.md). Current IO reports add `policy`, `authority`, per-attempt `sequence` and nullable file `authority_scope`; diagnostics/execution are 0.10. In 0.14 scoped FS uses native directory handles; legacy ambient IO retains the canonical-path race limitation. Exact lifetime/containment and compatibility rules are in [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md).

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.
