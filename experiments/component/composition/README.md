# Inventory table and selected-item details

This reversible example composes ordinary source modules. Parent `Props`, `State`, `Event` and `View` records/enums expose the same three fixed roles: `init`, `update` and `view`. `Table` and `Details` event wrappers are explicit data; `ui.Node<E>` is an ordinary recursive generic enum. There are no new UI keywords or runtime function/descriptor IDs in events.

The unchanged table implements all 16 items, exact Int64 identifiers and cents, bounded stock changes, Unicode filtering, selection, sorting and theme. `State.table` is the sole inventory checkpoint. The full `View` contains the table and selected-item details from those same values, so detail adjustments update the corresponding table stock even when filtering hides the selected row. Close clears selection without changing stock. `props.json` wraps the original inventory properties as `{ "table": ... }`.

All imports remain inside this example directory, apart from the sealed standard result module. `table.origin` and `props.json` preserve the verified experiment's exact bytes. Only stale preparation-status comments change in `app.origin`, `details.origin` and `ui.origin`; their executable source stays unchanged. The parent View calls the existing fully validated table View first, then uses `details.view_after_table_validation` only after successful validation of those exact immutable Props/State. The details module retains its fully validated standalone `view` wrapper. The projection helper's documented caller precondition is ordinary source discipline, not compiler-enforced privacy or a new ownership guarantee.

After source promotion and a current compiler build, inspect the example with:

```powershell
cargo run --offline --locked --bin origin -- project-check experiments/component/composition/app.origin
cargo run --offline --locked --bin origin -- project-component-manifest experiments/component/composition/app.origin
python -X utf8 tools/build_component.py experiments/component/composition/app.origin --release --target native --out artifacts/component-composition/release-native
python -X utf8 tools/build_component.py experiments/component/composition/app.origin --release --target wasm32-unknown-unknown --out artifacts/component-composition/release-wasm
```

These commands are usage instructions, not a claim that this relocated source epoch has passed. Every build must retain fresh compiler/source/entry/lock/product identities. Earlier artifact proofs belong to their recorded paths and bytes; their receipts must not be relabelled as evidence for these files.

The corresponding host uses the optional owned nested-Filter queue policy, manifest-derived nominal child events, full typed two-pane admission and atomic checkpoint restoration. It drains the exact owned search draft before saving, closes on uncertain restoration/retention, preserves focus ownership and defers stock highlighting until both panes commit. The narrow Text/Button/Group adapter has bounded data and event ownership; it is not the permanent frontend framework or type/layout/memory/backend decision.

The [component contract](../../../docs/COMPONENT_GUEST.md), [full frontend vision](../../../docs/FRONTEND_VISION.md) and [twenty-package plan](../../../docs/EXECUTION_PLAN.md) retain the broader project requirements. This example does not establish universal performance superiority, production security or completion of the whole language. Core limits and existing wire/native ABIs remain unchanged; Source-level package visibility, richer UI/layout/assets/SSR, concurrency and all other packages remain on the same full-project roadmap.
