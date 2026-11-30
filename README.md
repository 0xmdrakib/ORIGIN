# ORIGIN

ORIGIN is an experimental, general-purpose programming language designed for humans and AI tools, with readable source and compiler-checked program structure.

**Source extension:** `.origin` · **Status:** Experimental · **Checkpoint:** `0.32.0` (development on hold)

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
- Snapshot-validated project renames with recoverable disk transactions.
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

## Tech stack

- Rust 2024 — compiler, runtime, CLI and language server.
- Serde and serde_json — structured compiler protocols.
- cap-std — capability-based filesystem access.
- Python and Node.js — verification, benchmarks and browser tooling.

## Documentation

[Start here and resume later](docs/MAINTENANCE.md) · [Language specification](docs/LANGUAGE_SPEC.md) · [Architecture](docs/ARCHITECTURE.md) · [Roadmap](docs/ROADMAP.md)

---

## License

This project is proprietary and confidential. See the [ORIGIN Proprietary License](LICENSE).
