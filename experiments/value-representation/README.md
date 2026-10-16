# Boxed nominal-value representation experiment

`cases.json` is a closed inventory of twenty actual ORIGIN programs. Its fixed
fields are `name`, `source`, `expected_output`, `error`, `io` and `measure`.
Exactly one of `expected_output` or `error` is present as a non-null value.
Output entries are ordinary stdout lines without terminators. Source filenames
are stable: nominal IDs and diagnostic paths depend on those names.

The six successful `measure: true` cases cover a flat 32,768-element Int value
copy and update, 128 nonempty record constructions/copies, 128 payload-enum
constructions/copies/matches, 128 mixed Result successes/failures, and 256 empty
record or empty-variant constructions/copies/comparisons. These deliberately
include workloads that may become worse after adding payload allocations.
They remain inside the current runtime quotas and contain fixed literal inputs.

The remaining cases check nested record/list/enum copy isolation, closure
snapshots, successful and failed Result propagation, record/enum depth and weight
boundaries, logical copy-work exhaustion, copied/captured read authority, and
writer finish/returned-error/propagated-error/trap/missing-finish exits. Resource
cases use a fresh granted directory per engine. Reader input is exactly the four
bytes `row\n`; each writer leaves the six bytes `prefix`, including aborted exits.

`tests/value_representation.rs` compares AST, reconstructed IR reference and
direct IR execution using the existing compiler APIs. Its independent generated
record/enum mutations and lowered IO budget check supplement the retained cases.
`tools/value_representation_demo.py` compiles actual native programs through the
existing locked build helper and compares deterministic counters, outputs,
diagnostics and IO across four execution paths. Only elapsed time and the
engine-specific frame summary are excluded from equivalence comparisons.

The client retains query JSON under `value-representation-demo`, build receipts
under `value-representation-builds/{name}`, and exact source copies under the
demo's `files` directory. Measurement cases use the release compiler and release
native builds; other conformance cases use the debug compiler/build profile.
This client collects conformance evidence, without inventing timing samples or
changing the independent process-measurement framework. Historical paired
measurements and layout observations are separate artifacts owned by their
respective clients. These fixtures establish neither universal speed nor memory
or security claims.
