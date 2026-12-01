# Start, test and refactor an ORIGIN project

Install ORIGIN from this checkout with Rustup, Rust 1.94.1 and a platform linker:

```sh
cargo +1.94.1 install --locked --path .
```

`origin init` takes a new directory whose parent already exists. It creates `origin.json`, a script, a pricing module, a test script and a Git ignore file for the edit journal. It refuses an existing destination, even if empty.

```sh
origin init checkout
cd checkout
origin check
origin run
origin test
```

The unit price is `250` and the total for four items is `1000`, both in cents. The test script checks totals for zero and four items. `origin test --ir-vm --json` returns a structured report from the typed IR engine. `origin inspect --json` reports the checked import graph and symbol bindings. See the [test workflow](TEST_WORKFLOW.md) for discovery and execution rules.

## Read a measurements file

The [latency report](../examples/latency-report/main.origin) reads `latency-ms.txt` from a directory you grant it. Each nonblank line contains a latency in whole milliseconds. From this repository's root, run:

```sh
cd examples/latency-report
origin check
origin test
origin run --explicit-io --allow-read .
```

The included file produces:

```text
line 3: invalid digit at position 0
line 5: negative latency
accepted=4 rejected=2
min_ms=0 max_ms=45
```

To process your own small dataset, place a file of the same name in another directory and pass that directory to `--allow-read`. The report reads one line at a time under ORIGIN's execution and IO budgets. An empty dataset produces counts only. The [decimal parser](COLLECTIONS.md#recoverable-decimal-input) returns typed errors that other applications can handle differently.

## The project manifest

The nearest `origin.json` is selected when you run a pathless project command. Its directory is the project root, even when you start under a subdirectory. To add manifest support to an existing project, save this file at its root and set `entry` to the appropriate `.origin` file:

```json
{
  "schema_version": "origin.project-manifest/0.1",
  "entry": "main.origin"
}
```

An entry such as `src/main.origin` can import a sibling directory within the same project. Manifest-based test discovery skips nested projects with their own `origin.json`. Explicit file commands such as `origin run script.origin`, `origin project-run checkout/main.origin` and `origin test checkout` still select the given path directly.

The [manifest schema](schemas/project-manifest.schema.json) has two required fields. The CLI rejects unknown fields, duplicate keys, linked, malformed or oversized manifests, and entries outside the portable relative path rules. An invalid nearer manifest stops the command with exit code 1. A pathless command outside a project reports a usage error with exit code 2. Relative IO grants passed on the command line still resolve from the invocation directory. The manifest selects source only.

## Prepare a checked rename

Run this in a shell that redirects native stdout as UTF-8 bytes, such as Bash or PowerShell 7.4 or newer:

```sh
origin rename-plan main.origin 4 15 item_price_cents --json > checkout.rename.json
```

`main.origin` is relative to the project root. Line and column start at one, and columns count Unicode scalar values. The selection is on `unit_price_cents` in `pricing.unit_price_cents()`. The compiler uses the same symbol resolution as its language server, finds the declaration and references in the checked graph, and rechecks the proposed rename. A collision or changed binding rejects the plan. For an explicit entry path, the earlier `origin project-rename-plan ENTRY MODULE LINE COLUMN NEW_NAME` command is also available.

On success the command prints an `origin.project-apply/0.1` request and leaves source files untouched. Review `expected_sources` and `reviewed_sources` in `checkout.rename.json`. They contain the complete reachable source, so keep the file with the same care as the source itself. After review, pass it unchanged to apply:

```sh
origin project-apply . checkout.rename.json --json
origin run
origin test
```

The report lists `main.origin` and `pricing.origin` as changed. The program output and tests stay the same for this example. If a source in the reviewed graph changes before apply, ORIGIN refuses the stale request. Regenerate the plan from the current code and review it again. The existing [transaction and recovery commands](DISK_TRANSACTIONS.md) cover interrupted writes.

A plan covers the import graph of the given entry. Separate programs and test entry files can have their own references. Run their checks after a rename and inspect those entry points before changing a shared API. Module aliases, builtins and standard library declarations are outside this rename workflow.
