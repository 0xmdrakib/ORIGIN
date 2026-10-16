# ADR 0032: ordinary typed component bridge

Status: reversible 0.31 implementation experiment. Intermediate `run-21cohcfn` passed 51 stages and independent component/browser audits; actual interaction testing exposed a toolbar/Cancel focus defect. The amended focus source still awaits its own final gate and actual focus/browser proof. The 0.30 baseline remains separately retained. This does not decide permanent frontend syntax, framework, lifecycle or backend policy under [founding section 26](../FOUNDING_PROMPT.md).

## Problem and alternatives

The compiled one-shot guest executes the full current IR but exchanges script output and virtual file observations. A useful browser application needs typed properties/state/events/views, exact nominal relationships, bounded safe data exchange and commit behavior when a role fails or is cancelled. All twenty packages and the full frontend ambition remain required.

| Alternative | Concrete benefit | Obligation/tradeoff |
| --- | --- | --- |
| Ordinary function/library composition | Reuse checked source records/enums/generics, exact signatures and source tooling; replaceable host adapters | Define eligible data/effects, role/lifecycle/commit policy and typed event/View validation explicitly |
| Narrow declarative layer | Could express common component/layout/event relationships compactly | Needs evidence for readability, composition, lowering, diagnostics, accessibility and lifecycle; a prototype must not become permanent UI syntax by accident |
| Persistent/batched guest roles | Could avoid repeated instance/data preparation and keep application state near execution | Adds authority/state ownership, partial failure, cancellation and reentrancy obligations; correctness/performance must be compared |
| Fresh one-role calls | Simple disposable ownership, source-bound data, explicit candidate State and view validation | Repeated instance/data copying and two calls per transition; no performance advantage assumed |

Rust AOT/core Wasm reuses the existing static emitter/kernel for this bounded adapter. Direct Wasm, WASI and JS retain their alternatives and obligations in [ADR 0031](0031-wasm-one-shot-guest.md). WASI grants are unnecessary for the first deny-all component. No choice removes the full current IR or substitutes a reduced toy backend.

## Selected provisional adapter

Compile ordinary init(Props), update(Props,State,Event) and view(Props,State), returning canonical Result<State/State/View,UiError>. Require exact concrete nominal identities, record/record/enum/record/enum models, declarations-only entry, no Fn/opaque/resource/unbound data even in hidden variants/phantom arguments, and no reachable supported host effects. Static descriptors are compiler-created and never Deserialize authority.

Four separate component 0.1 families carry source artifacts/manifest, fixed-role data invocation and complete observed result. Every Int/observation is a canonical decimal string. No caller function/type IDs, print/VFS transcript or virtual snapshot enters the bridge. Actual materialization uses Core metering and discloses accepted/constructed/encoded node counts and consumed input work separately. Typed UiError, source diagnostic, boundary invariant and unavailable transport remain distinct.

Use one fresh native process/Wasm instance per role. The parent holds an init/update State candidate, calls view freshly, and commits only after validation/render success. Cancel/error/stale generation retains the prior state. A fixed useful inventory renderer supplies the first application and text-only/keyboard/cancellation evidence, without choosing permanent declarative UI syntax or automatic reactivity.

The focus amendment is an adapter repair: capture host-owned keys/node plus focus-intent version, invalidate on newer focus/pointer intent, respect IME composition and hidden/inert/disabled/detached targets, and choose a usable fallback after an action becomes disabled. This version is independent of Worker/controller epochs and public wire versions. Actual toolbar/Cancel focus proof remains required; no permanent frontend focus/lifecycle model is chosen.

## Acceptance and decision boundary

Require compiler rejection fixtures for all eight host effects and data exclusions; exact generic/nominal/canonicalResult identity; full 28-operation core retained; strict malformed/Int64/depth/node/weight/duplicate fixtures; actual failed materialization ledgers; native/Wasm parity plus ordinary-source AST/reference/VM semantic oracles; independent source/tool/lock/binary/response audit; actual browser transitions/focus/text/CSP/cancel/stale/nonadoption evidence. No future pass or timing ratio is assumed.

A separately pinned, genuinely compiled Svelte template and plain-JavaScript reducer provide a bounded comparison with the same typed inventory results. Retain actual installed dependencies/generated bundle, two warmups/nine rotated serial samples and independent raw-statistic checks. Full ORIGIN attempts include fresh Workers/typed exchange/evidence retention, while render-only intervals share precomputed Views. Next-frame callback intervals do not establish paint/INP or controlled-cache performance, and this fixture chooses no permanent framework.

The intermediate snapshot's actual evidence includes four builds/41 cases/82 profile observations/26 negatives/245 samples; main browser 84 attempts (83 available/one cancel, 69 native joins), hostile-text two/two joins, invalid-props one/one join and comparison 44/44 joins with equal Views/16 rows. Source manifest `55160507ed58bea613203b50302247ee562aebf163a2505e4293fa9fbd9f01c8` and archive `48dd61f01f5a4321119ac55d37dfea21df93895174a118d317b6635ef66afcee` bind those observations. [COMPONENT_GUEST.md](../COMPONENT_GUEST.md) links exact captures. This historical pass does not cover the amended focus code or close the full frontend gates.

[COMPONENT_GUEST.md](../COMPONENT_GUEST.md) specifies bounds, result stages and unavailable outcomes. Descriptor/IR/effect audits share checked compiler queries and are not a new type/effect proof; execution paths share Core primitives. Hard termination cannot fabricate cleanup. Fresh-role copies may be costly and a later measured batch/library/declarative comparison remains justified. Full composition/style/motion/assets/accessibility/i18n/graphics/rendering/SSR/hydration and every broader package remain. Only a proposed permanent foundational commitment needs owner approval after concrete alternatives and evidence; reversible implementation/testing continues.
