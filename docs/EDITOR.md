# Experimental editor server in package 0.20

`origin-lsp` is a working stdio Language Server Protocol adapter for one explicit ORIGIN workspace and entry graph. It exposes definition, references, hover, document symbols, compiler-validated rename and verified formatting. It owns unsaved editor text without changing source files or executing programs. The adapter was introduced in package 0.8. Package 0.9 adds bundled read-only source navigation. Current wire versions are listed in [SEMANTIC_MODEL.md](SEMANTIC_MODEL.md).

## Launch and configuration

```powershell
cargo build --offline --locked
target/debug/origin-lsp.exe --stdio
```

The process expects framed JSON-RPC on stdin, not terminal commands. Configure an LSP-capable client's server executable to the absolute `origin-lsp.exe` path, arguments to `["--stdio"]`, and file type/language ID to `origin`. Set the workspace folder to the directory containing the entry and its dependencies. The initialization parameters include:

```json
{
  "rootUri": "file:///C:/work/project",
  "initializationOptions": {"entry": "main.origin"},
  "capabilities": {
    "general": {"positionEncodings": ["utf-16"]},
    "workspace": {"workspaceEdit": {"documentChanges": true}},
    "textDocument": {"publishDiagnostics": {"versionSupport": true}}
  }
}
```

These are initialization **parameters**, inside an ordinary `initialize` JSON-RPC request. `entry` defaults to `main.origin`; nested normalized relative `.origin` entries work. `rootUri` is preferred; otherwise the first workspace folder supplies the root. One workspace/entry is served per process. Other workspace folders are not indexed. A root directory must already exist, but an opened entry or dependency may be new unsaved text.

No editor extension is bundled, installed or enabled. The independent process client in `tools/editor_demo.py` verifies interoperability messages; an actual interactive editor pilot, client-specific setup and packaging remain open. `cargo run -- ...` still selects the ordinary CLI through `default-run = "origin"`.

## Synchronization and source authority

`didOpen` takes ownership of a document's full text and integer version. `didChange` accepts full replacements and ordered incremental edits; each edit's range applies to the result of the preceding edit in that notification. A batch commits only after every edit, range length and capacity check succeeds. Versions must strictly increase. `didClose` removes the overlay and restores disk authority. Save/watched-file notifications refresh diagnostics; semantic requests reread closed reachable dependencies, so they do not use an old cached graph after an external file change.

Rejected changes and duplicate opens mark the document out of sync. Semantic project requests then fail with `-32803` instead of returning old bindings. A newer full replacement or close resolves the condition. Rejected oversized opens retain a bounded empty, unsynchronized ownership marker, so the server cannot silently substitute disk text. A 65th owned document cannot be tracked under the current limit: the server logs the condition and exits 1, requiring a restart with fewer documents. Notification errors use `window/logMessage`; JSON-RPC responses are never sent for normal notifications.

The project is rebuilt from exact current overlays plus bounded disk reads for each semantic request. This implements incremental **text synchronization**, not incremental parsing/type checking, persistent identities or a filesystem-atomic snapshot. The server is sequential; it has no in-flight cancellation, worker pool, debounce or background index. `$/cancelRequest` is ignored as a notification; the bounded synchronous request still completes. No latency or large-workspace performance claim is made.

## Positions and paths

The server chooses the first recognized offered encoding among UTF-8, UTF-16 and UTF-32, defaulting to mandatory UTF-16. It recognizes LF, CRLF and CR line endings. Lines/characters are zero-based. A column beyond the line length clamps to the line end as specified by LSP; nonexistent lines, reversed ranges and positions inside a Unicode scalar are rejected. Human CLI columns and compiler byte spans retain their separate existing meanings.

Line/encoding indexes scan each source once and store newline positions plus cumulative differences at non-ASCII scalar ends. Binary searches convert positions without rescanning a long line for every reference. CRLF's interior boundary maps to the preceding line end. Text changes rebuild the index from the preceding change's text. This is a source-position algorithm, not a grapheme cursor or normalization API.

Ordinary documents support only local `file:` URIs with empty or localhost authority. The exact read-only bundled URI `origin-stdlib:/io.origin` is the sole virtual-source exception. Percent escapes decode as UTF-8; raw query/fragment syntax, traversal and invalid escapes are rejected. The root may contain spaces, Unicode and escaped punctuation; module-relative paths retain the compiler's portable ASCII `.origin` rules. Lexical module paths identify overlays. Canonical targets/nearest existing ancestors must stay under the root, including symlink/junction paths; validation does not collapse an in-root alias into a different overlay key. Windows overlay matching tolerates ASCII case differences. UNC, remote and untitled documents are unsupported. Canonical checks are not race-free OS isolation.

## Feature behavior

| Method | Current result |
| --- | --- |
| `textDocument/definition` | Checked declaration Location, including cross-file types/constructors/variants/fields/bindings. Import aliases navigate to the imported module's start. Builtins and positions outside name tokens return null. |
| `textDocument/references` | Sorted deduplicated Locations from resolved IDs, with `context.includeDeclaration`. Identically spelled unrelated locals/fields remain distinct. Alias references stay with that alias in its importing module. |
| `textDocument/hover` | Plaintext checked type/function signature or closed builtin contract, plus the occurrence range. Alias hover shows its target module. |
| `textDocument/documentSymbol` | Flat SymbolInformation for checked non-builtin declarations. If checking is unavailable, bounded syntax recovery supplies retained top-level function/record/enum outlines only. Recovery outlines do not establish validity. |
| `textDocument/prepareRename` | Checked name range and placeholder. Builtins/module aliases/bundled declarations cannot currently be renamed. |
| `textDocument/rename` | Existing project rename validation, including mapped nominal structures and reference bindings, converted into WorkspaceEdit. No files or buffers are applied by the server. |
| `textDocument/formatting` | Existing syntax-only verified formatter, returning one whole-document TextEdit when changed. Fixed style currently requires `tabSize: 4`, `insertSpaces: true`; other requested styles are rejected explicitly. |

All semantic project features require a completely checked reachable graph and synchronized buffers. A bad dependency prevents definition/reference/hover/rename results; the server does not pretend a last-good graph describes new text. Files outside the configured dependency graph can still format and expose recovered outlines. There is no completion, signature help, semantic token stream, type-definition query, debugger or project discovery yet.

For capable clients, rename returns `documentChanges` with current versions for open documents and null versions for closed files. Older clients receive the standard unversioned `changes` map. Compiler validation applies to the captured sources. Closed-file version null and unversioned edits cannot enforce an exact disk compare-and-swap; the client remains responsible for review, staleness handling and apply. No transaction, crash recovery or behavioral-equivalence guarantee is added by LSP. Existing exact-source CLI rename previews remain available.

## Diagnostics, transport and bounds

After initialized/open/change/close/save/watch events, the server publishes bounded syntax recovery diagnostics for owned buffers and the first strict project diagnostic. It deduplicates identical entries and clears former diagnostics after repair or disk reversion. Open versions are included only when the client advertises version support. E0700 marks lost buffer synchronization; E0701 explicitly reports truncated syntax recovery. Non-reachable buffers receive syntax checks only; an empty list is not proof of semantic validity. Project-wide semantic error aggregation remains missing. While a buffer is out of sync, strict project diagnostics are withheld.

Framing uses byte-counted Content-Length and ASCII CRLF headers; JSON content is UTF-8. Malformed JSON within a complete frame yields `-32700` and the next frame is still handled. Invalid JSON-RPC requests yield `-32600`; pre-initialization requests `-32002`; unsupported methods `-32601`; invalid parameters `-32602`; failed checked operations `-32803`. Notifications before initialization are dropped except exit. Shutdown returns null; exit after shutdown returns process status 0, other exits/EOF without shutdown return 1. Broken/ambiguous/truncated framing is terminal, without speculative resynchronization. Only protocol frames go to stdout during serving.

Current bounds: 8 KiB headers, 8 MiB incoming message, 64 owned documents, 1 MiB per buffer and 4 MiB total buffered text. A change batch is limited to 1024 edits and 16 MiB of reindexed source text; exceeding either marks the buffer out of sync for full-text recovery. Existing project source/module/import-depth and syntax bounds still apply. Output arrays are bounded indirectly by current source/graph limits, not a separate outgoing-message quota. These limits are development defenses, not a network service or hostile-input sandbox. Parent-process monitoring, outgoing-size accounting and asynchronous cancellation remain absent.

## Evidence

```powershell
cargo test --offline --locked --test editor
python tools/editor_demo.py
```

Tests use an independent line/encoding oracle over 206 hand-written/generated texts, real fragmented stdio frames, dependency/buffer edits, invalid/stale versions, rejected scalar splits, exact renamed ranges, copied source preservation and capacity/framing boundaries. The public demo opens unsaved Unicode text, resolves the parser definition and 10 enum type sites, obtains 10 versioned rename edits across two files, applies them in a separate client-owned project, checks it and verifies equal complete output. Breaking a dependency disables navigation; repair restores it. Its transcript and copied sources live under ignored `artifacts/editor-demo/`. See [PROGRESS.md](PROGRESS.md) for actual executed results.

The implementation follows the published [LSP 3.17 specification](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md), including [position encodings](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/position.md), [ordered document changes](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/textDocument/didChange.md) and [WorkspaceEdit capability negotiation](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/types/workspaceEdit.md). This is a tested subset adapter, not full LSP conformance certification or evidence of a productivity advantage. All wider [acceptance gates](ACCEPTANCE.md) remain active.

An additional Windows junction integration regression is retained as explicitly ignored: managed-host setup returned `Access is denied`. Run `cargo test --test editor junction_alias -- --ignored` on a host allowing local junction creation. It is not counted as passed; the canonical/lexical policy review and ordinary URI/root-boundary tests are narrower evidence.

## Read-only bundled IO source

Initialize advertises `capabilities.experimental.originVirtualDocument: true`. The experimental request `origin/virtualDocument` accepts `{"uri":"origin-stdlib:/io.origin"}` and returns `{"uri":...,"languageId":"origin","text":...,"readOnly":true}`. The same API accepts reachable bundled `origin-stdlib:/result.origin` and `origin-stdlib:/fs.origin`; unknown URIs fail with -32602. A client must register a content provider for the URI to display returned source; no such extension is installed here.

Definition and references navigate actual bundled declarations and user references using that URI. Hover and checked symbols use the same source graph. Opening it as a mutable buffer is rejected without replacing bundled authority; formatting and rename of library declarations fail with -32803. User symbol renames still work and leave the bundled text exact. No IO operations execute in the language server. Regression tests cover virtual text, spans, cross-file references and rejected modifications; interactive editor support remains unverified. See [IO.md](IO.md).

## Host-effect query in package 0.10

Initialize also advertises `capabilities.experimental.originEffects: true`. `origin/effects` requires `{}` and returns `origin.effects/0.8` for the completely checked reachable graph, using current synchronized editor sources. This extension returns compiler UTF-8 byte spans with exact sources, rather than standard LSP line/character positions. Broken dependencies and lost synchronization fail with -32803; unsupported parameters fail with -32602. It never executes programs or grants authority. CLI, server regression tests and an independent framed client verify overlays, repair and close; no interactive-client pilot is claimed. See [EFFECTS.md](EFFECTS.md).

Package 0.11 adds source-owned generic records/enums/functions, scoped parameter navigation and checked edits under these existing rules; see [GENERICS.md](GENERICS.md).

Package 0.12 adds compiler-owned `std:result`, postfix propagation, bare-result acknowledgement and typed operator tooling; current revisions and exact rules are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). Legacy IO enums and their authority/physical-effect semantics remain compatible.

Package 0.13 adds opaque symbol navigation/hover and entry-only root-function hover. Unsaved helper code that tries to acquire a root makes checked queries fail; repairing the overlay restores the exact current effect report. Standard FS definitions, references and virtual source use `origin-stdlib:/fs.origin`, with the existing read-only rules. [AUTHORITY.md](AUTHORITY.md) records current schemas, authority-aware sites and independent Unicode/LSP evidence.

Package 0.15 exposes resource declarations/owned-binding hover, using-keyword readonly definition, borrow references and mapped lifetime-aware rename. A Unicode unsaved alias that would escape its reader makes checked effect/rename queries fail; repair restores exact current results. The independent resource client applies versioned WorkspaceEdit output to copies and compares execution/IO traces. See [RESOURCES.md](RESOURCES.md).

Package 0.16 exposes writer resource definitions, finalizer owner-only hover and checked lifetime/obligation-aware edits. Unsaved borrowed finalization is rejected; repair restores current analysis. Independent Unicode CLI/LSP rename preserves full read/write/finalization traces. See [WRITERS.md](WRITERS.md).

Package 0.17 navigates named function references and typed callback bindings, hovers structural Fn types, renames both new reference roles and exposes immutable virtual `std:list` source. The independent function client verifies Unicode overlays, broken-signature effect rejection and repair. See [FUNCTION_VALUES.md](FUNCTION_VALUES.md).

Package 0.18: Capture-token/body navigation targets the original binding. Hover explains copy_immutable even for an original var; anonymous keyword hover is read-only for rename. Checked capture/value/generic edits preserve descriptors and unsaved Unicode sources; broken mutation blocks effect queries until repair. See [CLOSURES.md](CLOSURES.md).

Package 0.19: Native callback references keep normal source binding identity. Builtin contract hover exposes callback indexes/type rules; readonly virtual-library parameter definitions and user callback rename remain checked. Execution measurements are CLI/Rust APIs, not a query-server execution command. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).

Package 0.20 bounds encoded URIs and retained document locators, validates portable relative paths before filesystem probing and preserves owned buffers if locator exhaustion stops the session. Name/token/type admission errors clear after valid unsaved repair; checked rename keeps compiler host limits. See [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md).
