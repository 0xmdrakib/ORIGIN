# Typed inventory component experiment

[inventory.origin](inventory.origin) implements ordinary typed `init(Props)`,
`update(Props, State, Event)` and `view(Props, State)` functions. Each returns the
compiler-owned `std:result.Result` with the same nominal `State`, `View` and
`UiError` identities. A compiler-derived static sidecar describes these concrete
types and fixed roles. The invocation selects a role and supplies typed data;
it cannot supply executable function IDs, type definitions or host grants.

[props.json](props.json) contains a useful 16-item inventory with Unicode names,
an SKU above JavaScript's exact integer range, prices in integer cents and stock
bounds. The source composes property/state validation, formatting, stable sorting
and row construction through ordinary functions and records. Filtering is case
sensitive and compares the actual Unicode text. Numeric sorting supports SKU,
stock and inventory value. The catalogue limit belongs to this example.

The browser renderer consumes the typed `View` with native tables, form controls,
keyed rows and `textContent`. Search owns its draft immediately, preserves text
composition and coalesces pending Filter events. Theme tokens support light,
dark and system appearance. Stock feedback uses one cancellable opacity animation
with the system reduced-motion preference and an explicit Reduce motion control.
The display preference is host state rather than inventory business state.

Every role runs in a fresh, disposable Worker and Wasm instance. The parent
publishes a candidate State only after a separate View call and complete typed
View validation/rendering succeed. A rejected update preserves the checkpoint;
cancellation invalidates the attempt identity and discards late results. A failed
DOM restoration closes the controller and reports visible-state uncertainty.
Session capture synchronously stops new events, settles an already-owned search
draft, drains retained attempts and then freezes the final checkpoint.

[build_component.py](../../tools/build_component.py) retains checked IR/effects,
the static manifest, compiler/source/lock/toolchain hashes, actual Cargo logs and
the resulting native or Wasm bytes. Wasm builds use no default native-host feature,
panic abort, a linked 16 MiB stack and a 512 MiB memory ceiling. The six component
mailbox exports are a separate provisional host contract. The existing script
mailbox and native runtime ABI retain their own contracts.

[component_demo.py](../../tools/component_demo.py) runs a closed 41-request
inventory corpus across matching debug/release native and Wasm builds. It joins
actual ordinary-source AST/reference-IR/direct-IR oracles with independent Python
integer arithmetic and a hand-written JavaScript BigInt reducer. Direct role-call
metrics, frames, bridge observations and IO compare exactly after removing only
elapsed time. Ordinary source oracle transcripts have their own wrapper work and
compare among those three engines. The client also retains admission, malformed
input, one-shot, hostile-clock and parent-cancellation cases. Actual public JSON
samples live in its `contracts` subdirectory; receipts and observer reports have
separate versions.

[Inventory.svelte](Inventory.svelte) is a genuine independently compiled keyed
template for a local comparison. Published Svelte 5.57.2 and esbuild 0.28.2 are
pinned in [the comparison dependency lock](../../tools/component/dependencies/package-lock.json).
Run [prepare-dependencies.py](../../tools/component/prepare-dependencies.py) explicitly
before the regression gate. It installs only under artifacts with scripts disabled;
the gate's benchmark build uses the completed installation and records its regular
package files, lock, generated code and local asset bytes. Unused npm `.bin` shims
are excluded from that package-file inventory.

The optional browser comparison uses two warmups and nine serial samples. Full
ORIGIN paths include Worker startup, typed transport and evidence-retention HTTP;
the JavaScript/Svelte reducers execute in the parent. Render-only observations
share precomputed Views, and ORIGIN/plain JavaScript share the same DOM renderer.
Commit and next-frame callback intervals are distinct observations. Cache state
is uncontrolled. These comparisons do not establish a universal speed ranking,
paint latency or INP.

This bridge is reversible research toward reusable frontend components. Richer
composition, forms, routing, network assets, SSR/hydration, graphics and broader
animation remain part of the frontend roadmap. The first bridge uses static typed
invocation because a manually encoded print/VFS transcript adds encoder drift and
host-effect dependencies. That alternative can be compared in a later experiment.
No new source syntax, permanent UI framework or long-term resource policy is
selected here.

Primary framework references: [Svelte compiler](https://svelte.dev/docs/svelte/svelte-compiler)
and [keyed each blocks](https://svelte.dev/docs/svelte/each).
