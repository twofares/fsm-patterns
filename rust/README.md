# fsm-patterns-rust

Std-only Rust teaching port of [the Kotlin implementation](../kotlin). Classical finite-state
machines, a little hierarchy and concurrency, and CSP-style refusal, as ordinary
functions. There is no FSM, statechart, or SCXML crate. Copy a vignette into a
product. Do not wrap this package in a machine trait or a transition registry.

The OKF bundle `fsm-patterns` records the same decisions: no third-party engine,
pure declare / boundary apply, `Refused` with no domain, and product tables from
pure steps only.

## Commands

From this directory:

```bash
cargo test
cargo run --quiet --bin demo
cargo run --quiet --bin export
```

`cargo test` drives the shipped steps, boundary helpers, timer bag, automatic drain,
player `engage`, and `export_all_document`. `demo` runs the live vignettes.
`export` prints the Markdown tables and Mermaid. The committed `export.md` is that
output. Regenerate it with `cargo run --quiet --bin export > export.md`.

`.github/workflows/ci.yml` runs, on push and pull request: `cargo fmt --check`,
`cargo clippy --all-targets --all-features -- -D warnings`,
`cargo clippy --lib -- -D warnings -D clippy::unwrap_used -D clippy::panic`,
`cargo test --all-targets --all-features`, `python3 tools/check_policy_boundary.py`,
and `python3 tools/check_std_only.py`. The policy check fails if any
`src/*/policy.rs` mentions `crate::timer`, `crate::boundary`, `crate::bag`,
`VirtualClock`, `TimerPort`, `RecordingBag`, `CrossCuttingEnv`, `apply_accepted`,
`apply_offer`, `apply_refusal`, or `apply_fragments`. `crate::effect` and
`TimerIntent` stay legal in a pure step. The std-only check fails if `Cargo.toml`
contains `[dependencies]`, `[dev-dependencies]`, or `[build-dependencies]`.

## Documentation

| Doc | Role |
|-----|------|
| **This README** | Rules, layout, and the total vs partial fork |
| [`docs/glossary.md`](docs/glossary.md) | Plain-language and as-built terms |
| [`docs/origins-and-sources.md`](docs/origins-and-sources.md) | Why the sample exists, and what this port keeps |
| [`docs/authoring-guide.md`](docs/authoring-guide.md) | Add a machine, a boundary, a bag, an export |
| [`docs/timers-and-automatic.md`](docs/timers-and-automatic.md) | `TimerIntent`, `TimerPort`, `automatic_step`, `drain_automatic` |
| [`docs/in-process-vs-interproc.md`](docs/in-process-vs-interproc.md) | Live field vs load / store / deliver |
| [`export.md`](export.md) | Generated product tables and Mermaid |
| [`docs/machine-examples-visual.html`](docs/machine-examples-visual.html) | Structural diagrams for the in-process machines, including parallel composition and hiding |

## Rules

**Pure steps only declare.** `traffic::policy::step`, `traffic::policy::automatic_step`,
`file_protocol::policy::step_offer`, `connection::policy::connection_step`,
`door::policy::latch_step`, `door::policy::swing_step`, `door::policy::guard_refusal`,
`player::policy::step_offer`, `handoff::policy::handoff_step`, and
`dispatch::policy::external_step` take and return data. They do not take a
`CrossCuttingEnv`, a port, or a `VirtualClock`.

**Boundaries apply.** `boundary::apply_accepted` and `boundary::apply_offer` assign
the successor, then apply cross-cutting (audit, metric, trace), then domain.
`boundary::apply_refusal` applies cross-cutting only. `boundary::apply_fragments`
applies each fragment's cross-cutting, then that fragment's domain. The caller
assigns the leaf after `apply_fragments` returns. Hierarchy does not use
`apply_accepted`.

**Refuse cannot carry domain I/O.** `effect::OfferOutcome::Refused` has `reason`,
`next`, and `cross_cutting`. It has no domain field. `apply_offer` runs domain
only on `Accepted`. Container guards use `apply_refusal`. An unhandled hierarchy
step is cross-cutting only. `HandoffStep::Refused` and `DispatchStep::Refused`
have no domain field. A concealed dispatch name is refused the same way.

**Timers are domain arm/cancel intents.** `effect::TimerIntent<E>` sits inside the
domain list (`LightEffect::Timer`, `ConnectionEffect::Timer`, `PlayerEffect::Timer`).
There is no third outcome list. A pure step does not read a clock. `Arm` stores
`id: String`, `delay_ms: u64`, and `event: E` — the event enum, not a label string.
`Cancel` stores `id` only. `timer::TimerPort<E>::poll_due` removes due
`ScheduledTimeout<E>` values and returns them, including `event`. It does not step
the machine. `fire_due_timeouts` re-enters `handle` or `engage` with `timeout.event`.
`TimerIntent::export_label` takes a label function. Each vignette passes its event
`label()` at the table edge (`LightEffect::export_label`, `ConnectionEffect::export_label`,
`PlayerEffect::export_label`).

**Automatic drain fails hard.** `automatic::drain_automatic` returns
`Ok(AutomaticDrainResult)` only when no eventless edge remains. `DrainFailure::Bound`
and `DrainFailure::Cycle` are different errors. The default cap is
`DEFAULT_MAX_MICROSTEPS` (32). Success has no truncated flag. `TrafficLight::handle` returns `Result<LightState, DrainFailure>`. It drains ε
from the successor before it applies, so Flash goes to Red and re-arms the red
dwell. `Err` leaves the light unchanged. `TrafficLight::fire_due_timeouts` calls
`handle` and returns the same `Result`. On `Err`, that timeout and every later
due timeout go back into the bag. `demo_text` returns that `Result`.
`src/bin/demo.rs` reports a broken policy with `expect`. Library code does not
turn `DrainFailure` into a panic.

**In-process and inter-proc share one offer-apply order.** In-process vignettes
keep a live state field and pass `|next| state = *next` plus a local port.
`player::PlayerEngagement::engage` loads from `SessionStore`, calls the same
`player::policy::step_offer`, then the same `apply_offer` with `|next| store.store(*next)`
and a domain closure that delivers thin-player commands and timer intents. Refuse
still persists the self-successor, emits cross-cutting, and delivers nothing.
One engagement is one session. Two instances do not share store, commands, or
timers. `VirtualClock::share` may share a timeline.

## Layout

| Module | Role |
|--------|------|
| `effect` | `StepResult`, `OfferOutcome`, cross-cutting families, `TimerIntent<E>` |
| `boundary` | `apply_accepted`, `apply_offer`, `apply_refusal`, `apply_fragments` |
| `hierarchy` | `path_from_root`, `plan_transition`, `PlanTransition`, `dispatch_with_delegation` |
| `timer` | `VirtualClock`, `TimerPort<E>`, `ScheduledTimeout<E>` |
| `automatic` | `drain_automatic` |
| `bag` | `RecordingBag` |
| `traffic` | Total light, dwell, Flash ε |
| `file_protocol` | Partial file menu |
| `connection` | Hierarchy and Online watchdog |
| `door` | Latch ∥ Swing and container guards |
| `handoff` | Alphabetised parallel: shared rendezvous, private events |
| `dispatch` | Hiding and internal choice over a two-party rendezvous |
| `player` | Stateless engagement |
| `export_doc` | Pure product tables and Mermaid |

Cross-cutting families are `Audit`, `Metric`, and `Trace` on one list. Domain
types stay in the vignette (`LightEffect`, `FileEffect`, `ConnectionEffect`,
`LatchEffect`, `SwingEffect`, `PlayerEffect`).

Each vignette is a parent file plus a `policy` submodule (`traffic.rs` and
`traffic/policy.rs`). Pure steps and those domain types live in `policy`
(`traffic::policy::step`, `file_protocol::policy::step_offer`,
`connection::policy::connection_step`, `door::policy::latch_step`,
`door::policy::swing_step`, `door::policy::guard_refusal`, `player::policy::step_offer`,
`handoff::policy::handoff_step`, `dispatch::policy::external_step`).
The live machines stay in the parent: `TrafficLight`, `FileProtocol`, `Connection`,
`DoorSystem`, `PlayerEngagement`, `Handoff`, `Dispatch`. The parent does not re-export the policy step.

## What a product copies

Copy the pure function and the small apply call. Keep I/O in the domain closure.
For a partial protocol, use `OfferOutcome` so a refusal cannot name a domain
intent. For a tree of states, plan fragments, `apply_fragments`, then assign.
Arm and cancel timers in the domain list, in the order the port should see them.
Do not add a framework trait that machines must implement to register transitions.

- Make state and event `Copy` enums. Pass them by value into the pure step.
- Make the domain type an enum of intents. The live method is the only place that performs them.
- Keep cross-cutting in `CrossCuttingEffect`. A domain enum that contains audit, metric, or trace has mixed the two lists.
- For a stateless session, do not add a current-mode field. Load, step, store.

## Machine kinds

| Kind | Sample | Pure surface | Boundary | Export |
|------|--------|--------------|----------|--------|
| **Flat (total)** | TrafficLight | `traffic::policy::step` → `StepResult` | `apply_accepted`; `handle` → `Result<LightState, DrainFailure>` | `product_evaluate_total` |
| **CSP / partial** | FileProtocol | `file_protocol::policy::step_offer` → `OfferOutcome` | `apply_offer` | `product_evaluate_offer` (`ProductOffer`) |
| **Partial + inter-proc** | Player | `player::policy::step_offer` → `OfferOutcome` | `PlayerEngagement::engage` + `apply_offer` | Boundary vignette (no product table) |
| **Hierarchical** | Connection | `connection::policy::connection_step` → `HierarchyStep` | `apply_fragments`, then assign | `product_evaluate_hierarchy` (`ProductHierarchy`) |
| **Orthogonal** | DoorSystem | Region `step`; `guard_refusal` → `Option` | Region: `apply_accepted`; guard: `apply_refusal` | Compose region tables |
| **Parallel** | Handoff | `handoff::policy::handoff_step` → `HandoffStep` | Assign participants that took the event; domain only on accept | Boundary vignette (no product table) |
| **Hiding / internal** | Dispatch | `dispatch::policy::external_step` → `DispatchStep` | Refuse concealed names; store every continuation | Boundary vignette (no product table) |
| **Timers** | Light dwell; Online watchdog; player track-end | Domain wraps `TimerIntent<E>` (`event: E`) | `TimerPort<E>` on the live machine or the engagement | Timer labels (no clocks) |
| **Automatic (ε)** | Flash → Red | `traffic::policy::automatic_step` | Drain the successor before apply; `handle` returns `Result` | `product_evaluate_automatic` |

### Total vs partial (the main fork)

**Total** and **partial** answer one question:

> Given the fixed set of events this machine knows about, must **every** event
> be handled in **every** state, or may some events be declined?

A traffic light always has an answer for “timer fired” or “emergency” (the
answer may be “stay flashing”). That is **total**. A file handle does not
always accept `Read` or a second `Open`. The legal operations right now are a
**menu**. Illegal ones are **refused**. That is **partial**.

| | **Total** | **Partial (refuse-capable)** |
|---|-----------|------------------------------|
| **What happens on an event?** | Always a real transition (a new state, or a self-loop that stays put and still handles the event). | **Accept** or **refuse**. Refuse is a branch of the pure result. |
| **Everyday analogy** | Every button always does something. | Greyed-out menu items. |
| **Conversation rules** | Closed set of events; all are always legal. | A small **protocol**: only some moves are legal after others. |
| **Pure type** | `StepResult { next, cross_cutting, domain }` | `OfferOutcome::Accepted { next, cross_cutting, domain }` or `Refused { reason, next, cross_cutting }` |
| **Boundary helper** | `apply_accepted` | `apply_offer` — domain runs only on `Accepted` |
| **Sample** | TrafficLight | FileProtocol — `Open` while already open is refused |
| **Export tables** | Every state × event cell is an accept row | The same grid; some cells are refuse (observability labels only) |

```text
Total:    step(s, e)        →  StepResult            →  apply_accepted
Partial:  step_offer(s, e) →  Accepted | Refused    →  apply_offer
                                                         (domain only if Accepted)
```

`Refused` has `reason`, `next`, and `cross_cutting`. It has no domain field, so
a decline cannot name a lamp write, a file op, or a remote command.

Use **total** when every known event is always meaningful, including self-loops
that re-arm timers or refresh a lamp. Use **partial** when the machine has a
menu of legal operations and illegal ones must be declined with cross-cutting
only.

Hierarchy, orthogonality, parallel composition, hiding, timers, and ε change
**shape** or **when** a step runs. They still sit on this fork.

| Kind | In plain language | Total or partial? |
|------|-------------------|-------------------|
| **Hierarchical** | States form a tree. Leaving a leaf can exit parents; entering can enter parents. Effects are ordered fragments. The pure result is `HierarchyStep` (`Handled` / `Unhandled`). The boundary is `apply_fragments`, then assign. | Unhandled is refuse-like. Connection leaves handle some events and pass others up. |
| **Orthogonal** | Two machines run at once (Latch ∥ Swing). Each region is total. The container can still guard an illegal combination with `apply_refusal`. | Total regions, plus partial guards. |
| **Parallel** | Two partial participants with alphabets. A shared event is a rendezvous. A private event advances one side. The pure result is `HandoffStep`. | Partial. A shared refusal is derived from a participant menu. |
| **Hiding / internal** | Concealed sync events run by themselves. The pure result is `DispatchStep`, and an accept lists every continuation. | Partial, and nondeterministic once names are hidden. |
| **Timers** | “Fire this event later.” The pure step lists `TimerIntent::Arm` / `Cancel`. `TimerPort<E>` schedules them. When due, `timeout.event` re-enters `handle` or `engage`. | Same kind as the host machine. |
| **Automatic (ε)** | After an external event, an intermediate state may finish by itself. `automatic_step` plus `drain_automatic`. Export marks those rows with `ε`. | Same dual-sink shape as the host. |

Pick the outcome shape by kind:

- **Total** → `StepResult` + `apply_accepted`
- **Partial** → `OfferOutcome` + `apply_offer`
- **Hierarchy** → `connection_step` → `HierarchyStep` + `apply_fragments`
- **Parallel** → `handoff_step` → `HandoffStep`; assign only participants that took the event
- **Hiding / internal** → `external_step` → `DispatchStep`; keep every continuation
- **Timers / automatic** → the host kind’s two lists; the port and the drain run at apply time

### Parallel composition

`handoff` is alphabetised parallel of a sender and a receiver. `Transfer` is in
both alphabets, so it is a **rendezvous**: the step accepts only when both
offer it, both participants advance, and domain runs sender then receiver. If
either refuses, the composition refuses, neither state changes, and there is
no domain list. `Load` is only in the sender alphabet, so it advances the
sender and performs only `Stage`.

Use parallel composition when every participant must offer the event. A single
menu such as FileProtocol has one acceptance set, so it cannot require a
second party. A state tree such as Connection bubbles inside one machine; an
unhandled event means no node handled it, which is not "the other party
refused." An orthogonal container guard such as DoorSystem is an outside
predicate: the latch does not offer `Open`, and the guard is not derived from
two menus. The handoff refusal is derived. `Transfer` while the sender is idle
fails because the sender's menu omits it, even though the receiver offers it.

### Hiding

`dispatch` hides `RouteLeft` and `RouteRight`. Those events still run, once,
as soon as both participants offer them. The caller cannot engage them by
name, and cannot keep the pre-hidden state by declining to offer them.
`Submit`, `AckLeft`, and `AckRight` stay externally offerable. After the
concealed step the external menu is the post-step menu, and the concealed
name is not an external transition.

Use hiding when internal wiring must proceed without the environment seeing it
or blocking it. This is where a deterministic network becomes nondeterministic.
Before hiding, offering `RouteLeft` selects the left branch. After hiding,
that offer is not a transition, and both branches are possible.

### Internal events

The concealed synchronizing events are internal. After `Submit`, no further
external event is required for the menu to change from `[Submit]` to
`[AckLeft]` and `[AckRight]`. The pure result lists both continuations. The
caller does not choose the branch, and offering a hidden name does not select
one. Taking `AckLeft` performs only the left continuation's domain.

Use internal events when the environment must not choose the branch. Return
every continuation. Do not flip a coin and drop the other one.

Terms: [`docs/glossary.md`](docs/glossary.md). Recipes: [`docs/authoring-guide.md`](docs/authoring-guide.md).

## Must / must not

| Must | Must not |
|------|----------|
| Pure step returns dual-sink outcomes only | Ports, clocks, or `apply_cross_cutting` inside a pure step |
| Kind-correct shared `apply_*` | Domain on refuse; hierarchy via `apply_accepted` |
| Machine-local domain enum of intents, applied in the vignette | Nest cross-cutting in the domain enum; a third outcome field for timers |
| `accept_transition_cross_cutting` / `refuse_cross_cutting` with machine extras | A hand-rolled accept/refuse list that drops the shared preamble |
| Export from pure functions, registered in `export_all_document` | Export from a live `Connection::new` (init runs entry); clocks or `poll_due` in an evaluator |
| `TimerIntent::Arm { id, delay_ms, event }` stores the event enum | `thread::sleep`; clocks in a pure step; a string event key parsed back into an event |
| `automatic_step` + `drain_automatic` (`Err` on bound or cycle) | A success value that means “truncated”; a public `Completion` event unless it is truly external |
| Return every internal continuation | A coin flip that discards the other branch; a hidden name the caller can offer to force it |

## Next steps

- **Terms:** [`docs/glossary.md`](docs/glossary.md)
- **Origins and the port:** [`docs/origins-and-sources.md`](docs/origins-and-sources.md)
- **Author a machine:** [`docs/authoring-guide.md`](docs/authoring-guide.md)
- **Timers / Flash ε / watchdog:** [`docs/timers-and-automatic.md`](docs/timers-and-automatic.md)
- **In-process vs inter-proc:** [`docs/in-process-vs-interproc.md`](docs/in-process-vs-interproc.md)
- **Visual structure:** open [`docs/machine-examples-visual.html`](docs/machine-examples-visual.html)
- **Product tables:** regenerate `export.md`; read the effects column for dual-sink labels
