# 0021: Explicit compiler and editor admission budgets

Status: provisional implementation experiment, package 0.20. Names, module identity and limits remain reversible prototype policy; permanent fundamental choices still follow founding section 26.

Problem: byte-sized source caps alone did not bound repeated path/type metadata. A 4,925-byte virtual project produced 3,034,853 bytes of inspection with a long module component. Compound type expansion and retained editor locators need their own work boundaries.

| Alternative | Benefit | Cost / next evidence |
| --- | --- | --- |
| Only retain source/module count limits | Fewer controls | Identity repetition and generated types amplify admitted input |
| Explicit portable inputs and measured work budgets | Early errors, independent counters and host-configurable aggregate work | Conservative rejection; charging overhead and implementation-specific units |
| Intern all types/IDs and introduce a compact query store first | Broader sharing and lower retained representation cost | Migration/equivalence work; still requires input and expansion limits |
| Use a process memory/time sandbox alone | External containment for hosted compilation | Does not provide source-level diagnostics or remove in-process amplification |

Implement input and work budgets now, retain interning/query-store/IR work, and keep OS containment separate. Inventory source identities before building type interfaces. Charge retained semantic type JSON bytes without constructing a serialized buffer. Keep bounded type expansion independent of configurable aggregate work. Share project budgets and preserve limits across checked edits. Stop the editor when a new buffer ownership event cannot fit its locator budget.

Publish limits/used counters in successful inspection, revise affected source/wire contracts and exercise boundary/rejection/repair cases through Rust and independent CLI/LSP clients. [ANALYSIS_LIMITS.md](../ANALYSIS_LIMITS.md) defines semantics and evidence limitations. The full founding requirements and acceptance gates remain unchanged.
