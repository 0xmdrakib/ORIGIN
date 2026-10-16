# Ordinary component composition

ORIGIN 0.32 adds a useful inventory/detail composition experiment over the
[existing typed component bridge](COMPONENT_GUEST.md). Four ordinary source
modules in `experiments/component/composition/` share one inventory State. The
table and details panes display the same stock, selection and totals. All
sixteen inventory items, exact Int64 identifiers, integer-cent prices and the
10,000-step/64 MiB Core admission budgets remain part of the example.

The current source revision's status comes from the matching source manifest,
archive and actual reports in `artifacts/verification/latest.json` and retained
baselines. The earlier private composition probes bind the finalized 0.31
compiler plus their own staged host files; their passes do not verify a changed
0.32 source tree. [Progress](PROGRESS.md) records that history separately.

## Source and authority

`app.origin` declares parent `Props { table }`, `State { table }`, a closed
`Event` with Table and Details payloads, and `View { table, details }`.
`table.origin` owns inventory rules. `details.origin` translates its Increase,
Decrease and Close events into ordinary table events. `ui.origin` defines the
closed Text, Button and Group tree used by the detail View.

Parent `view` validates and constructs the table View before calling
`details.view_after_table_validation` with the same immutable Props and State.
That helper's ordinary-source caller precondition avoids repeated validation
that exceeded the unchanged fuel budget in the first experiment. Standalone
`details.view` still validates both inputs. The helper name does not create
compiler privacy, linear ownership or a special authority boundary.

The compiler checks nominal model identities, canonical Result, the entire
exported data graph and all reachable host effects using the existing bridge.
JSON describes checked compiled roles; it cannot select arbitrary functions or
create type identity. Each role uses a fresh runtime/Worker with denied guest IO.
The package bump retains execution/diagnostics 0.17, native ABI 2, component host
ABI 1 and the existing component wire families.

## Parent queue and commit

`createController` accepts an optional trusted synchronous pending-event policy.
Its default preserves the original inventory Filter behavior. The composed
profile explicitly recognizes the nominal parent Table wrapper and child
Filter event, retaining one latest owned search event during pending work.
Other pending mutations are rejected. Typed admission and detached immutable
copying precede the policy. A throwing, asynchronous, non-Bool or reentrant
policy cannot replace the retained queue. Custom JavaScript policies are trusted
host code and need their own review.

`createComposedProfile` derives the actual nominal parent, child and tree types
from a checked manifest. It validates the complete parent View, table profile
and bounded detail tree before DOM mutation. `createAtomicRenderer` applies
both synchronous panes before the parent adopts candidate State. If application
fails, it attempts both restorations from the previous checkpoint. Failed
restoration or input freezing marks visible state uncertain, freezes the
session and prevents a successful capture claim.

The detail tree renderer permits Text, Button and Group nodes with copied typed
events and safe text content. Admission bounds 512 nodes, depth 16, 128 controls,
64-byte ASCII keys, 512 scalar values per visible text and 256 KiB aggregate
text. Events have separate depth/node bounds. HTML, arbitrary attributes, URL
actions and executable callbacks are outside this profile. The adapter consumes
admitted ordinary data in a trusted host realm; it is not a JavaScript Proxy or
host-code isolation mechanism.

## Input, focus and motion

Saving preflights owned draft validity and composition state before freezing
producers. A pending search followed by an empty draft must retain that empty
draft even when it equals the currently committed query. The final owned event
is dispatched before waiting for the controller and retained HTTP observations
to settle. A 65-scalar query remains correctable, and synthetic composition
tests are distinguished from actual OS input-method testing.

Keyboard/focus restoration respects the existing focus-intent version and
newer external intent. Closing details can return focus to the usable search
field. Mobile-width navigation permits horizontal table scrolling and a visible
focus destination. Normal stock highlighting is deferred until both panes and
interaction gates commit successfully; rollback, failure, freeze and disposal
discard it. Reduced motion suppresses the highlight.

## Reproducible checks

The engineering gate explicitly includes the original host/controller/focus
tests plus the new queue, atomic restoration, owned-draft, deferred-highlight
and bounded-tree suites. The useful composition client builds fresh debug and
release Native/Wasm products and checks all 79 role cases. Separate ordinary
source callers execute through AST, reference IR and direct IR. Direct-call
Native/Wasm counters compare with each other; wrapper construction and printing
costs compare only among the three ordinary-source engines.

```powershell
python -X utf8 tools/composition_demo.py
python -X utf8 tools/audit_composition.py
python -X utf8 tools/verify.py
```

For a separate local browser session, retain the independent proof outside the
producer's inventoried output directory, then open the printed loopback URL:

```powershell
python -X utf8 tools/audit_composition.py > artifacts/composition-audit.json
python -X utf8 tools/browser_composition.py --audit artifacts/composition-audit.json --out artifacts/composition-browser/session-1
```

The output directory must be fresh. After saving and closing that browser
session, `tools/replay_composition_browser.py` accepts its captured report,
current composition report/proof and a fresh output directory. It rechecks the
independent conformance proof before invoking the one fixed release Native
product for each completed actual input. `tools/audit_composition_browser.py`
independently checks those raw joins together with external driver interactions,
HTML, actual browser provenance and the ordered parent checkpoints.

Independent audits reconstruct business semantics and source callers, re-read
retained requests/results, validate checked descriptors and receipts, and bind
every result to its source/tool/product identity. Actual browser evidence also
retains external driver actions, HTML and executable identity separately from
page self-observations. Headless automation, synthetic composition events and
controlled failure tests retain their actual scope.

This experiment advances [the full frontend workstream](FRONTEND_VISION.md).
Routing, layout/style systems, assets, internationalization, accessibility,
graphics, sustained renderer performance and SSR/hydration retain their own
acceptance work. The [twenty work packages](EXECUTION_PLAN.md), human/agent
authoring and handoff, measured speed/security and founding section 26 owner
decisions continue to govern the project.
