# ORIGIN

**Clear code. Checked edits.**

ORIGIN is an experimental typed language for people and AI tools. Its compiler connects declarations to their uses across modules, so you can see exactly what a rename will change before applying it.

**Source extension:** `.origin` · **Status:** Experimental

[Website and quickstart](https://origin.rakibhq.xyz/)

---

## Overview

ORIGIN brings two core ideas together:

- **Readable programs:** familiar syntax, static types and explicit behavior.
- **Structured understanding:** compiler-derived semantic information, machine-readable diagnostics and validated code edits.

The project explores a coherent foundation for scripting, applications and efficient execution, with correctness and measurable performance guiding development.

## Features

- Generic functions, records and enums with exhaustive pattern matching.
- Typed collections, Unicode text operations and independent value copies.
- Function values, explicit closures and ordered map, filter and fold operations.
- File modules, typed error handling and source-level test discovery.
- Explicit IO authority, scoped resources and bounded execution.
- A formatter, language server and structured compiler inspection.
- Local projects with a runnable starter, source-level tests and a project manifest.
- Compiler-checked rename plans with reviewable changes and recoverable disk apply.
- Experimental typed UI components and browser composition.

## Execution targets

- **AST interpreter** for development and reference behavior.
- **Typed IR virtual machine** for direct execution.
- **Native executables** through experimental Rust code generation.
- **WebAssembly** through experimental compiled guests and browser tooling.

## Example

```origin
fn add(left: Int, right: Int) -> Int {
    return left + right;
}

let answer = add(20, 22);
print(answer);
```

## Start a project

With Rust 1.94.1 installed through Rustup, run these commands from the repository root:

```sh
cargo +1.94.1 install --locked --path .
origin init checkout
cd checkout
origin check
origin run
origin test
```

The example calculates prices in integer cents. [Try a checked cross-file rename](docs/PROJECT_WORKFLOW.md) to see how ORIGIN prepares and validates a change for review.

For a file-processing example, the [latency report](docs/PROJECT_WORKFLOW.md#read-a-measurements-file) reads measurements one line at a time, reports invalid rows and summarizes the valid samples.

## Tech stack

- Rust 2024 for the compiler, runtime, CLI and language server.
- Serde and serde_json for structured compiler protocols.
- cap-std for capability-based filesystem access.
- Python and Node.js for verification, benchmarks and browser tooling.

## Documentation

[Project workflow](docs/PROJECT_WORKFLOW.md) · [Language specification](docs/LANGUAGE_SPEC.md) · [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md)

---

## License

ORIGIN is available under the [MIT License](LICENSE).
