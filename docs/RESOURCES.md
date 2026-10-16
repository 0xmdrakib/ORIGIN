# Scoped read resources in ORIGIN 0.15

Package 0.29 extends the shared reader/resource policy to [bounded virtual directories](VIRTUAL_IO.md), retaining cursor/UTF-8/budget/normal-exit cleanup behavior. Native physical-file observations below retain their original scope. Hard termination is not evidence that guest cleanup or a final ledger ran.

Status: implemented, reversible source/runtime experiment. ORIGIN now owns a native text reader in a `using` block and closes it on every supported block exit. This adds a concrete non-escaping borrow discipline; it does not select ORIGIN's permanent general memory, ownership, destructor or concurrency model. [ADR 0016](DECISIONS/0016-scoped-read-resources.md) records the comparison and costs.

## Write a scoped reader

```origin
import "std:fs" as fs;
import "std:io" as io;
import "std:result" as result;
fn first(root: fs.ReadDir) -> result.Result<Text, io.Error> {
    using file = fs.open_read(root, "input.txt") {
        let line = fs.read_line(file)?;
        return result.ok(line.text);
    } else error {
        return result.err(error);
    }
}
```

Entry code acquires a read directory under the existing [authority rules](AUTHORITY.md), then passes it to this function. Use `--explicit-io` to disable legacy ambient bypass. `using` requires an acquisition call returning compiler-owned `fs.ReadOpenResult`, a success body and an explicit `else error` body. Open failure binds ordinary `io.Error`, never enters the success body and acquires no owned reader. `_` discards the error binding. Both branches participate in normal all-path return and unreachable checks. The reader and error bindings have separate immutable scopes.

`resource Name;` declares a nominal, representation-free resource type. Unlike copied `opaque` authority types, resource values cannot be aliased into ordinary bindings, containers or returned values. Only the compiler's private host bridge produces `fs.ReadFile` values. User resource declarations can describe types but currently have no producer or user-defined acquisition/close protocol. They have no source constructor, fields, printing or equality.

## Borrow through helpers

```origin
fn next(file: fs.ReadFile) -> result.Result<fs.TextLine, io.Error> {
    return fs.read_line(file);
}
```

A direct resource parameter in a non-generic function borrows its caller's live reader. It shares that reader's cursor; it does not own or duplicate the native file. The helper can return data and errors, while ownership remains with the `using` block. The binding is immutable even though reads advance external cursor state. Functions do not capture script bindings in the existing language, and there are no closures or function values.

The compiler rejects storing/returning resource types or acquisition envelopes, making an ordinary local alias, placing resources in Lists/records/enums, passing them as unrestricted generic arguments or declaring generic functions with resource borrow parameters. Ordinary non-generic parameters may borrow the resource leaf, not a resource-carrying envelope. These conservative rules apply to all declared resource types; user aggregates cannot hide a resource indirectly. Copied `ReadDir`/`CreateDir` opaque authority still works with generic forwarding. Rich owned transfer, generic borrow constraints and capture/coherence rules remain later work.

| Code | Meaning |
| --- | --- |
| E0270 | `open_read` occurs outside a `using` initializer |
| E0271 | Resource alias, storage, return or envelope escape |
| E0272 | Invalid `using` initializer shape/protocol |
| E0273 | Resource instantiates an unrestricted generic or generic borrow signature |

Existing constructor/type/printing/immutability errors retain their codes. A generic expression can also fail ordinary ambiguity checking before its resource arguments are resolved. No unchecked Any/conversion is introduced to make a rejected program pass.

## Streaming API

Bundled read-only `std:fs` adds `resource ReadFile`, `ReadOpenResult { Opened { file: ReadFile }, Failed { error: io.Error } }` and `TextLine { text: Text, end: Bool }`.

| Function | Result | Behavior |
| --- | --- | --- |
| `open_read(root: ReadDir, path: Text)` | `ReadOpenResult` | Acquire one regular native file for the owning `using` block |
| `read_line(file: ReadFile)` | canonical `Result<TextLine, io.Error>` | Borrow and advance its cursor, preserving exact UTF-8 line content |

A line includes its LF and any preceding CR. A final unterminated line is returned with `end=false`; the next call returns empty text with `end=true`. An empty file returns that EOF record immediately. Repeated EOF reads remain EOF, while still consuming IO attempts. Decoding occurs on complete lines, so a multibyte scalar split across the 8192-byte read buffer is not mistaken for invalid UTF-8. Invalid data returns InvalidUtf8; a failed reader keeps its failure until closed rather than silently skipping bytes.

Native reads prefetch within remaining bounds. Byte reports count physical transfers, including prefetched data not yet returned as lines. Already charged buffered data does not consume bytes again. At an exact exhausted bound, one lookahead byte distinguishes EOF from excess; the probe is counted. Growth beyond the per-file bound returns TooLarge, and shared host-byte exhaustion returns LimitReached. This prevents a truncated successful line. Readers share the existing host byte/attempt limits and retain the [native directory boundary](NATIVE_FILESYSTEM.md); contents are not a consistent snapshot and blocking IO has no cancellation/deadline guarantee.

## Close and failure behavior

The owning scope closes before normal fallthrough, return, break, continue, propagated Result error or runtime diagnostic leaves it. Nested owners close inside out. A returned data value is evaluated before close and contains no resource references. The caller receives it after close. Borrowed helpers cannot close the owner: no source close API or private-close intrinsic is exposed.

Close removes and drops the native file directly; it executes no user cleanup code, consumes no interpreter fuel/work budget and cannot be vetoed by exhausted IO/authority attempts. Resource close preserves the pending Result or primary runtime diagnostic. Primitive traps retain existing buffered-output behavior. The read-only close has no source-level close-error result; this does not specify dirty-writer/transaction/async cleanup semantics.

A run checkpoint also closes newly acquired temporary readers if evaluation fails before their `using` binding can be established. It preserves readers already owned by a trusted embedding host before execution. Host APIs expose sealed ReadHandle borrows, open/read/close operations and close reasons; foreign, closed or revoked tokens cannot read. Closing an owned token remains possible after revocation. IDs never reuse within a host, and token copies do not reset any budget. Safe public APIs do not expose raw handles or allow token construction/serialization.

## Bounds and audit

Hosts may lower `IoLimits.readers` from its maximum of 32 live native readers, including to zero. Capacity returns when an owner closes. Successful opens consume the existing maximum 256 file attempts, and each can close only once, so the separate resource event array has at most 512 entries without imposing a close veto. Native line buffers are separately bounded by the file/host read limits; they are not unbounded interpreter values. Returned Text and copied values retain interpreter size/depth/work checks.

IO reports require `resources` with live/peak/opened/closed handle counts and ordered open/close events. Each event identifies a resource label, authority scope and close reason (null on open). File events add nullable `resource` and operations `open_read`/`read_line`. A shared sequence orders retained authority, file and resource events. Resource labels are audit identities, not credentials. Paths are requested relative labels, not a claim about a file's current namespace name. Normal fresh CLI runs finish with zero live readers; an embedding host can intentionally retain its own preexisting resources.

The independent client merges all three arrays, checks issued scopes, unique sequences, matching opens/closes, counts, physical bytes and publication after reader release. Resource failure does not roll back an earlier file creation. A later trap preserves the already written report and the earlier close reason.

## Compiler and editor contract

Syntax adds `resources` and flattened `using` statement fields. Checked types add `{"Resource":{"id":...,"name":...}}`; symbols add `resource` and `resource_binding`; value references use role `borrow`, and the using keyword references its read-only resource declaration with role `resource`. Required `resource_scopes` records bind exact keyword/initializer/body/else spans, owner and binding IDs, acquisition/resource/error types and `scope_exit_all_control_paths`. Checked rename maps and compares this lifetime contract, including both branches and error bindings.

The host-effect query adds `resource_close`, with source-owned sites targeting `implicit:close_read` and authority source `resource`. Acquisition and line operations are file_read sites with argument authority. This is conservative call/scope inspection, not a general effect type system or complete lifetime/dataflow proof. A denied acquisition can have a static close site and no actual close event. LSP resolves `using` to immutable `origin-stdlib:/fs.origin`, describes owned/borrowed bindings, rejects unsafe unsaved aliases and supports checked versioned rename/repair.

Package is 0.15.0: syntax 0.11; standalone semantic/inspection/rename families 0.12; project families 0.9; recovery 0.7; diagnostics/execution 0.11; effects 0.3. Format remains 0.3. New keywords `resource` and `using` cannot be rename targets. Clients must explicitly accept the new revisions rather than infer compatibility from the package number.

## Evidence and next work

The streaming [example](../examples/resources/main.origin) acquires/narrows read/create authority, borrows the reader into helpers, parses rows, closes on return/row error and then publishes a sum. Run `origin project-run examples/resources/main.origin --explicit-io --allow-read DATA --allow-create OUTPUT --json` with existing `DATA/inbox/input.txt` and `OUTPUT/outbox`. `python -X utf8 tools/resources_demo.py` executes 64 real-file oracles, lifecycle/byte checks, invalid programs, publication/trap evidence and actual CLI/LSP rename over Unicode overlays with identical IO traces.

Rust regressions exercise UTF-8 buffer boundaries, CRLF/final/empty lines, shared budgets and growth probes, wrong/closed/revoked handles, bounded logs, nested LIFO owners, every exit kind, fuel/work/depth traps, 32-owner limits, host/run ownership separation, metadata and escape rejection. The larger using payload is boxed and parsed/checked/executed in separate helpers so ordinary nested statements retain their earlier stack protection; its prior stack-overflow regression was repaired and rerun. Manifest-bound full-gate evidence belongs to [PROGRESS.md](PROGRESS.md) and `artifacts/verification/latest.json`.

General owned transfer, user resource protocols/destructors, dirty-write close obligations, structured cancellation, asynchronous IO, generic borrow constraints, native/FFI lifetime integration and cross-platform/race/dependency review remain explicit next packages. The full ORIGIN requirements and acceptance gates are unchanged; this experiment supplies a concrete resource foundation for them.

Package 0.16 extends this baseline with owned writers, borrowed chunk writes, owner-only typed finalization, explicit successful-exit obligations and primary-error-preserving abort. Read/write resources share 32 owned slots under IoLimits.resources; current protocol/compatibility details and evidence are in [WRITERS.md](WRITERS.md). Earlier package-specific statements above describe their introduction stages. General transfer, custom close/destructor protocols, cancellation and all wider goals remain open.
