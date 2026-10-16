# ADR 0009: bounded synchronous host IO experiment

Status: **provisional experiment implemented in package 0.9**. No permanent effects, capability, resource or language-wide error decision. Founding section 26 still governs those commitments.

## Problem and experiment

Embedded text examples cannot establish practical file-processing usefulness or reveal real error/authority interactions. Add one narrow path: bundled ORIGIN `std:io` functions read UTF-8 text and exclusively create a new text file, using existing nominal enums/exhaustive match. Give the host independent read/create roots, deny both by default, and retain bounded effect evidence even when execution later traps. Keep handles within each host call, so the experiment does not invent user-visible lifetime or cleanup rules.

`WriteResult::Err` carries creation state and acknowledged bytes. Returning only an error would hide files left by partial write or sync failure. Existing files must survive any attempted replacement. Exclusive creation follows [Rust OpenOptions](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html); full-content publication remains non-atomic. Sync behavior follows [Rust File](https://doc.rust-lang.org/std/fs/struct.File.html).

## Alternatives and costs

| Alternative | Benefit | Cost / reason for current staging |
| --- | --- | --- |
| Keep IO entirely external | No authority/lifetime implementation | Cannot validate a useful ORIGIN file task |
| Ambient arbitrary paths | Familiar convenience | Hidden authority and accidental overwrite risk; inappropriate experiment default |
| Host grants for a whole execution | Small, useful, independent of syntax/type foundations | Functions share authority; static effect information absent; chosen only for this experiment |
| Passed language capability/handle values | Narrower authority and explicit resource flow | Requires unresolved alias/lifetime, generic and cleanup rules; investigate separately |
| Directory-handle capability backend | Avoid some path-resolution races with a suitable implementation | New dependency/platform integration and threat-model work; [cap-std Dir](https://docs.rs/cap-std/latest/cap_std/fs/struct.Dir.html) is a candidate, not installed or validated here |
| Streaming/async resources | Large files, cancellation and composability | Requires lifetime, cancellation, partial read/write and concurrency semantics; deferred |
| Temporary file plus publish/rollback | Better complete-content publication | Durable directory operations, race-safe ownership and recovery protocols needed; do not claim these from create_new |

The chosen standard-library wrappers have real declarations and ordinary compiler-derived type identities. Two private native contracts are registered only inside the bundled module. User function declarations/module aliases cannot take their reserved names; ordinary user modules cannot call them. This is a closed host boundary, not a public FFI or customizable intrinsic mechanism.

## Consequences and reversibility

The project graph now distinguishes file and bundled read-only sources. Exact bundle text participates in snapshots but cannot be overridden or renamed. LSP navigation uses a read-only virtual document. Inspection, diagnostics/execution and rename contracts advance to standalone revision 0.8 and project 0.5; syntax remains 0.7, recovery/format 0.3. An execution schema now covers successful output and bounded IO reports. Older rename requests are rejected explicitly.

Path checks, synchronous blocking, OS-dependent errors, lookahead accounting, partial effects and metadata exposure are specified in [IO.md](../IO.md). Canonical path checks are not race-free isolation. Windows tests and real CLI captures are the present evidence; Unix symlink/CI tests are prepared without an execution claim. No benchmark or production-readiness conclusion follows.

The change can be removed or replaced by deleting the bundled source, two private native contracts and the host adapter, while retaining useful IO/error/CLI test scenarios. No handles, effect annotations, package registry or permanent source syntax are introduced. Before a broader authority/resource model, compare passed capabilities, directory handles and resource cleanup on the same task, with adversarial replacement/cancellation/failure experiments and owner review of permanent rules.
