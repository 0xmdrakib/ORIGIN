# Explicit authority and opaque values in ORIGIN 0.16

Package 0.29 integrates [virtual directory authority](VIRTUAL_IO.md) alongside native directories. The same entry-only acquisition/delegation/narrowing/revocation rules apply, with shared bounded memory identities and explicit host configuration; no browser/OS persistence or Wasm execution follows.

Status: implemented, reversible interpreter experiment. Introduced in 0.13 and extended with native directory handles in 0.14, this extends the existing file task with authority passed as typed values. It does not settle permanent ownership, lifetimes, effects or native filesystem isolation. [ADR 0014](DECISIONS/0014-explicit-authority.md) compares the alternatives.

## Source boundary

```origin
import "std:fs" as fs;
import "std:result" as result;
import "std:io" as io;
fn read_input(root: fs.ReadDir) -> result.Result<Text, io.Error> {
    let inbox = fs.read_scope(root, "inbox")?;
    return fs.read_text(inbox, "input.txt");
}
match fs.read_root() {
    result.Result::Ok { value: root } => {
        match read_input(root) {
            result.Result::Ok { value: text } => { print(text); }
            result.Result::Err { error: error } => { print(error); }
        }
    }
    result.Result::Err { error: error } => { print(error); }
}
```

`opaque Name;` declares a nominal type without a source representation, constructor, fields, pattern payload or generic parameters. Opaque types can appear in signatures, records, enum payloads, Lists and generic applications. Ordinary user opaque declarations have no value-producing operation. Only the compiler's private host bridge produces standard authority values. Constructor attempts fail with E0260. Opaque values, and aggregates that can contain them, cannot be printed or compared for equality. Their type/declaration names remain inspectable. Generic forwarding checks the same rigid bodies as other types.

`std:fs` is actual immutable bundled ORIGIN source, alongside `std:io` and `std:result`. Its `ReadDir` and `CreateDir` are distinct opaque types; no implicit conversion exists. Copying/passing an authority delegates the same rights, shared directory handle and shared host budgets. These values are not affine resources or streamed file handles.

The public `read_root` and `create_root` functions may be called only from the entry script. Calls inside any user function, including unused functions and aliases, fail with E0261. This restriction is compiler-owned, not an arbitrary source annotation. Runtime entry-depth/bootstrap checks provide a second boundary. Entry code acquires roots and passes the chosen values to helpers; imported source cannot perform script initialization.

## Library API

Every result below is canonical `std:result.Result`; errors use `std:io.Error` unless noted.

| Function | Result payload | Authority |
| --- | --- | --- |
| `read_root()` | `ReadDir` | Entry only; acquire host read grant |
| `create_root()` | `CreateDir` | Entry only; acquire host create grant |
| `read_scope(parent: ReadDir, directory: Text)` | `ReadDir` | Existing descendant directory under parent |
| `create_scope(parent: CreateDir, directory: Text)` | `CreateDir` | Existing descendant directory under parent |
| `read_text(root: ReadDir, path: Text)` | `Text` | Read relative to passed root |
| `write_text_new(root: CreateDir, path: Text, text: Text)` | `Int`, error `WriteError` | Exclusively create relative to passed root |

`WriteError { error: io.Error, created: Bool, bytes: Int }` preserves partial-write information. File creation/synchronization failure and later interpreter traps do not imply rollback. The original path validation, UTF-8 behavior, file limits and physical-effect semantics in [IO.md](IO.md) apply to scoped operations too. Narrowing never creates a directory; it validates a nonempty portable relative path and descendant directory through the passed native directory handle.

## Launch policy is part of the boundary

```powershell
origin project-run examples/authority/main.origin --explicit-io --allow-read DATA --allow-create OUTPUT --json
python -X utf8 tools/authority_demo.py
```

Create `DATA/inbox` and `OUTPUT/outbox` first and put numeric lines in `DATA/inbox/input.txt`. The task creates `OUTPUT/outbox/report.txt`, retaining typed read/parse/write errors. Without roots it handles `AuthorityDenied` and performs no file operations.

**Use `--explicit-io` for passed-authority isolation.** This selects `explicit_authority` before execution and denies both legacy ambient `std:io` operations, even when roots are granted. The compatibility default is `ambient_compatible`: legacy operations can still use whole host roots. Passing only a child token does not isolate a helper while those ambient APIs remain enabled. Neither mode grants missing roots. Only `project-run` accepts these flags; duplicates and missing root arguments are usage errors.

Hosts use `IoHost::new_explicit` or `with_explicit_limits`; legacy constructors retain compatibility behavior. Host configuration is trusted. Safe public APIs cannot construct tokens or change their private issuer, generation, directory handle, kind or label. Tokens from another host, the wrong operation kind or an earlier revoked generation return `AuthorityDenied`. Clones preserve these checks. `revoke_authorities()` invalidates all existing copies by replacing the host generation, even if audit capacity is exhausted. It retains configured roots and existing budgets; an authorized later acquisition can issue a fresh token. This is host-wide revocation, with no source-level or lexical revocation API. Revoked copies still retain directory handles until dropped; revocation blocks use without forcing immediate resource release.

## Bounded execution evidence

File attempts and authority attempts have separate budgets, each at most 256; hosts may lower them. All scopes/clones share the original file/byte budgets. Acquiring/narrowing creates at most one label per successful operation and cannot reset any budget. The existing per-file limit is 1 MiB and total read/write limits are 8 MiB each. Denials count as attempts. Revocation always takes effect; unrecorded attempts increment their rejection counters.

Execution/diagnostic IO reports include `scoped_boundary: "directory_handles"`, `policy` and an `authority` report with attempted operations, omitted-limit count, revocations and retained events. Authority events contain operation, nullable scope/parent labels, relative path metadata and outcome. File events add nullable `authority_scope`. Every attempt advances a shared monotonically increasing `sequence`; merge the two retained event arrays by it to recover recorded order. Gaps can represent omitted attempts. Scope labels are audit identifiers, not credentials. Reports omit absolute host roots and token seals; Rust token Debug output also omits them. In-process trusted hosts still choose and possess their configuration.

The effect query now has eight ordered tags: `buffered_output`, `file_read`, `file_create`, `authority_read`, `authority_create`, `authority_narrow`, `resource_close`, `resource_finish`. Native sites identify authority source `none`, `ambient`, `entry`, `argument` or `resource`; passed-authority sites identify argument index 0. Call graph reachability still determines entry summaries. This is conservative inspection, not complete authority dataflow, an effect type system or enforcement policy.

## Tooling and compatibility

Current package is 0.16.0. Syntax is `origin.syntax/0.11`; semantic/inspection/rename families 0.13; project families 0.10; recovery 0.7; diagnostics/execution 0.12; effects 0.4; format remains 0.3. Checked types add `{"Opaque":{"id":...,"name":...}}`; programs include `opaques`; symbols add kind `opaque` and optional `entry_only: true`. False is omitted. Rename validates mapped opaque identity and entry restrictions. Source-derived IDs remain snapshot-local.

LSP definitions use read-only `origin-stdlib:/fs.origin`; virtual documents expose exact source, not values or host roots. Hover identifies opaque representation and entry-only acquisition. Standard source cannot be overridden, used as an entry, formatted or renamed. Unicode unsaved overlays, failed bootstrap edits and repaired effect queries are tested through actual framed LSP processes.

## Verified scope and next boundary

Rust tests exercise wrong-host/kind/generation tokens, clones/shared limits, revocation after log exhaustion, path and scope failures, printing/forgery, unused bootstrap calls, copied generic values, metadata, renames and mode bypass. The independent Python client executes 64 file-sum oracles, validates parent/sequence/scope relationships and partial-result fields, checks explicit versus compatibility behavior, then performs CLI rename and Unicode LSP queries without importing compiler code. [PROGRESS.md](PROGRESS.md) records the full gate.

Package 0.13 used canonical namespace paths and retained a replacement window. Package 0.14 replaces scoped FS lookup with shared native directory handles; [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md) specifies object identity, Windows pin/release evidence and remaining platform boundaries. Legacy compatibility IO retains canonical-path races. Native handles do not provide a process sandbox, content snapshot, general source ownership/cleanup, cancellation or streaming. No comparative performance, production security, Unix execution or general lexical lifetime guarantee is established.

Package 0.15 adds a concrete scoped read-resource protocol: using ownership, direct non-generic borrows, escape rejection, streaming UTF-8 lines and native close on every supported exit, with current schema revisions and evidence in [RESOURCES.md](RESOURCES.md). Earlier package-specific transport/lifetime statements above describe their introduction stages. General owned transfer, destructor/dirty-close obligations, generic borrow/capture rules and cancellation remain open; the full requirements are retained.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.
