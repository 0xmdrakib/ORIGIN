# Start, test and refactor an ORIGIN project

Install ORIGIN from this checkout with Rustup, Rust 1.94.1 and a platform linker:

```sh
cargo +1.94.1 install --locked --path .
```

`origin init` takes a new directory whose parent already exists. It creates a script, a pricing module, a test script and a Git ignore file for the edit journal. It refuses an existing destination, even if empty.

```sh
origin init checkout
origin project-check checkout/main.origin
origin project-run checkout/main.origin
origin test checkout
```

The unit price is `250` and the total for four items is `1000`, both in cents. The test script checks totals for zero and four items. `origin test checkout --ir-vm --json` returns a structured report from the typed IR engine. See the [test workflow](TEST_WORKFLOW.md) for discovery and execution rules.

## Prepare a checked rename

Run this in a shell that redirects native stdout as UTF-8 bytes, such as Bash or PowerShell 7.4 or newer:

```sh
origin project-rename-plan checkout/main.origin main.origin 4 15 item_price_cents --json > checkout.rename.json
```

`main.origin` is a module path relative to the entry's directory. Line and column start at one, and columns count Unicode scalar values. The selection is on `unit_price_cents` in `pricing.unit_price_cents()`. The compiler uses the same symbol resolution as its language server, finds the declaration and references in the checked graph, and rechecks the proposed rename. A collision or changed binding rejects the plan.

On success the command prints an `origin.project-apply/0.1` request and leaves source files untouched. Review `expected_sources` and `reviewed_sources` in `checkout.rename.json`. They contain the complete reachable source, so keep the file with the same care as the source itself. After review, pass it unchanged to apply:

```sh
origin project-apply checkout checkout.rename.json --json
origin project-run checkout/main.origin
origin test checkout
```

The report lists `main.origin` and `pricing.origin` as changed. The program output and tests stay the same for this example. If a source in the reviewed graph changes before apply, ORIGIN refuses the stale request. Regenerate the plan from the current code and review it again. The existing [transaction and recovery commands](DISK_TRANSACTIONS.md) cover interrupted writes.

A plan covers the import graph of the given entry. Separate programs and test entry files can have their own references. Run their checks after a rename and inspect those entry points before changing a shared API. Module aliases, builtins and standard library declarations are outside this rename workflow.
