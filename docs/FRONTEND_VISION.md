# Frontend research vision

Status: confirmed strategic requirement with experimental ordinary typed components, an inventory browser and inventory/detail composition. The finalized 0.31 evidence and current 0.32 [composition integration](COMPONENT_COMPOSITION.md) are recorded in [progress](PROGRESS.md). The capability map below remains the full workstream and its acceptance scope.

The goal is creative freedom with precise control: simple components should be easy to write, while sophisticated layouts, typography, transitions, graphics, data visualization and immersive experiences remain expressible. The language must not impose a visual aesthetic or depend on one styling framework.

## Architectural proposal

Use core values, modules, types, effects and resources to describe component inputs, state and event handlers. Explore a typed UI composition API or compiler-recognized composition layer, then lower a UI semantic graph into browser HTML, CSS and JavaScript with explicit DOM/rendering boundaries. Do not select new UI syntax until lifecycle and dependency semantics are understood.

Separate declarative structure and derived-state dependencies from scheduled effects. A renderer owns DOM updates; state ownership and subscriptions need well-defined lifetime/disposal rules. External mutable JavaScript is an explicit interop boundary, not assumed statically analyzable. Browser scheduling, user input and async work introduce effects that a purely static graph cannot erase.

## Required capability map

| Area | Long-term scope | Validation direction |
| --- | --- | --- |
| Composition | Components, typed properties, reusable design primitives, slots/composition alternatives | Reuse a component in distinct applications; reject invalid inputs |
| State | Reactive state, derived values, event handlers, explicit lifecycle | Dependency/cycle tests, disposal and async race tests |
| Layout | Responsive relationships, constraints, content-aware composition, spacing/sizing primitives | Multi-viewport browser tests, content stress and overflow checks |
| Visual design | Typography, adaptive typography, design tokens, themes, custom styling | Token type errors plus human review at different content sizes |
| Motion | State transitions, shared timelines, transforms, animation scheduling | Reduced-motion behavior, frame timing, interruption and cancellation |
| Reliability | Accessibility, focus/keyboard navigation, state exhaustiveness, typed events, resource usage | Static checks plus browser accessibility and interaction tests |
| Content | Internationalization, locale direction, asset/resource management | RTL, long translations, loading/failure states and asset sizing |
| Graphics | Vector/canvas, custom shapes, procedural visuals, shaders, GPU effects, 2D/3D, spatial interaction | Explicit backend tests, fallback paths, frame budgets and accessibility alternatives |
| Rendering | Client/server/incremental rendering, partial hydration where useful, efficient event handling | Compare bytes, hydration correctness, update counts and startup/frame latency |

Layout constraint solving is not automatically cheap or predictable. Start with browser layout primitives and explicitly scoped constraints before proposing a universal solver. Static state dependency extraction should be compared with dynamic subscription tracking; each has costs in expressiveness, recomputation and debugging. Animation needs runtime clocks, not only compile-time structure.

## Competing approaches

| Option | Benefits | Costs and unresolved issues |
| --- | --- | --- |
| Core library composition | Small language core, ordinary tooling and types | Might need awkward syntax; compiler optimization hooks need definition |
| Dedicated typed UI syntax | Concise structure and diagnostics | Parser/core complexity, language coupling, risk of a second programming model |
| Existing web framework adapter | Earlier useful interoperability | Framework semantics leak across boundaries; weak evidence of ORIGIN's own advantage |
| Independent scene graph/custom renderer | Broad graphics control | Large runtime, accessibility/text/layout burden and platform maintenance |

Recommendation for an experiment: compare library composition with a narrow typed declarative layer while using browser standards. Defer a custom renderer and native UI target until a concrete workload justifies them. This recommendation is provisional; the permanent frontend model requires owner approval after evidence.

## First frontend proof of concept (M4)

After module and effect/resource boundary experiments, build one component with typed props, one reactive counter and derived label, a typed click handler, responsive browser layout, a theme token, and an interruptible animation respecting reduced motion. Include keyboard interaction and accessible naming. Show both invalid prop diagnostics and correct browser behavior.

Measure generated JS/CSS/HTML size, startup work, state update count, disposal behavior, frame timing and authoring effort. Compare equivalent hand-written browser code and a current compiler-driven UI framework with identical behavior. Publish environment, repetitions and limitations. Visual judgment remains human; successful static checks do not prove beauty, usability or complete accessibility.

Frontend work must reuse the semantic inspection/edit protocol so a machine can inspect component dependencies and propose bounded changes. That integration is a research hypothesis, not a currently available component-edit operation.
