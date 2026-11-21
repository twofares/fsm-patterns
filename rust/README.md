# fsm-patterns-rust

Std-only Rust teaching port of [fsm-patterns](../fsm-patterns). Classical finite-state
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

## Rules

**Pure steps only declare.** `traffic::policy::step`, `traffic::policy::automatic_step`,
`file_protocol::policy::step_offer`, `connection::policy::connection_step`,
`door::policy::latch_step`, `door::policy::swing_step`, `door::policy::guard_refusal`,
and `player::policy::step_offer` take and return data. They do not take a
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
step is cross-cutting only.

**Timers are domain arm/cancel intents.** `effect::TimerIntent` sits inside the
domain list (`LightEffect::Timer`, `ConnectionEffect::Timer`, `PlayerEffect::Timer`).
There is no third outcome list. A pure step does not read a clock. `timer::TimerPort::poll_due`
removes due timers and returns them. It does not step the machine. The vignette
maps `event_key` back to an event and re-enters `handle` or `engage`.

**Automatic drain fails hard.** `automatic::drain_automatic` returns
`Ok(AutomaticDrainResult)` only when no eventless edge remains. `DrainFailure::Bound`
and `DrainFailure::Cycle` are different errors. The default cap is
`DEFAULT_MAX_MICROSTEPS` (32). Success has no truncated flag. TrafficLight calls
this after an external step so Flash goes to Red and re-arms the red dwell.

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
| `effect` | `StepResult`, `OfferOutcome`, cross-cutting families, `TimerIntent` |
| `boundary` | `apply_accepted`, `apply_offer`, `apply_refusal`, `apply_fragments` |
| `hierarchy` | `path_from_root`, `plan_transition`, `dispatch_with_delegation` |
| `timer` | `VirtualClock`, `TimerPort` |
| `automatic` | `drain_automatic` |
| `bag` | `RecordingBag` |
| `traffic` | Total light, dwell, Flash ε |
| `file_protocol` | Partial file menu |
| `connection` | Hierarchy and Online watchdog |
| `door` | Latch ∥ Swing and container guards |
| `player` | Stateless engagement |
| `export_doc` | Pure product tables and Mermaid |

Cross-cutting families are `Audit`, `Metric`, and `Trace` on one list. Domain
types stay in the vignette (`LightEffect`, `FileEffect`, `ConnectionEffect`,
`LatchEffect`, `SwingEffect`, `PlayerEffect`).

Each vignette is a folder. Pure steps and those domain types live in `policy`
(`traffic::policy::step`, `file_protocol::policy::step_offer`,
`connection::policy::connection_step`, `door::policy::latch_step`,
`door::policy::swing_step`, `door::policy::guard_refusal`, `player::policy::step_offer`).
The live machines stay in the parent: `TrafficLight`, `FileProtocol`, `Connection`,
`DoorSystem`, `PlayerEngagement`. The parent does not re-export the policy step.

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
