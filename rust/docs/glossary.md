# Glossary — dual-sink FSM sample (Rust port)

Terms as used in this crate. Overview: [README](../README.md).
How-to: [authoring-guide.md](authoring-guide.md), [timers-and-automatic.md](timers-and-automatic.md).

For the teaching comparison of **total vs partial** machines, see
[README — Total vs partial](../README.md#total-vs-partial-the-main-fork).

Entries are alphabetical. **API names** are Rust identifiers under `src/`.
Everyday and academic words used in the teaching docs are defined first under
[Background terms](#background-terms).

This crate is the std-only port of the Kotlin sample in `../fsm-patterns`.
The disciplines match. The names below are the Rust ones.

---

## Background terms

These are ordinary English or CS vocabulary as this sample uses them.

**ADT (algebraic data type)**
A type made of a fixed set of cases you can match exhaustively. In this
crate that is a Rust **enum**. Example: `LightEffect` has `DriveLamp` and
`Timer(...)`. “Domain ADT” means “the machine’s own enum of I/O intents.”

**alphabet**
The fixed set of events the machine knows about (and, loosely, the set of
states). A closed enum means those sets are closed in the type system: a new
event is a new variant. A **total** machine handles every event in that set
in every state.

**closed enum**
A Rust enum whose variants are the whole set, so `match` is exhaustive.
States, events, and domain intents are enums. The Kotlin sample used sealed
classes for the same closure. State and event enums in this crate are `Copy`;
pure steps take them by value.

**CSP (Communicating Sequential Processes)**
A classical concurrency / process model (Hoare and others). This sample borrows
three ideas and implements them as ordinary functions: a process may **offer**
some events and **refuse** others; two processes may run in **alphabetised
parallel**; **hiding** turns synchronizing events into **internal events**.
There is no CSP runtime, model checker, or channel library.

**engagement**
Whether the machine **takes** an event (accept) or **declines** it (refuse /
unhandled). Total machines always engage; partial machines may refuse.
Inter-proc docs also use **engagement instance** for one
[`PlayerEngagement`](#playerengagement) (one session boundary). “N engagement
instances” means N such boundaries.

**FSM (finite-state machine)**
A program that is always in one of a finite set of **states**, and changes
state when it sees an **event**. This crate implements FSMs as ordinary
functions. There is no FSM crate.

**GoF (Gang of Four)**
Shorthand for the classic *Design Patterns* book. The Connection sample is
inspired by hierarchical TCP-connection-style state machines in that
tradition. The Rust module is `connection`, not a package named `gof`.

**guard**
A check that says “this event is illegal in the current situation,” so the
machine refuses. Example: `door::policy::guard_refusal` declines opening the
door while the latch is locked. A guard is an outside predicate. It is not the
refusal derived by [parallel composition](#parallel-composition-alphabetised).

**hiding**
Removing events from the external alphabet while those events still run.
`dispatch` hides `RouteLeft` and `RouteRight`. The caller cannot offer those
names, and cannot decline them to stay in the pre-hidden state. `Submit` and
the acks stay offerable. After the concealed step the menu is the post-step
menu, and the concealed name is not an external transition. **Benefit:**
internal wiring proceeds without the environment seeing it or blocking it.
**When to use:** the environment must not take part in that wiring. Hiding is
where a deterministic network becomes nondeterministic: before it, offering
`RouteLeft` selects the left branch; after it, both branches are possible.

**I/O**
Side effects outside pure calculation: driving a lamp, opening a file handle,
opening a session, scheduling a timer. Those intents are listed in the
**domain** sink and performed only at the **boundary**.

**internal event**
A concealed event the composition takes by itself. After `Submit`, dispatch
changes its external menu from `[Submit]` to `[AckLeft]` and `[AckRight]`
with no further external event. Both continuations are in the pure result.
The caller does not choose the branch, and a hidden offer does not select
one. Taking `AckLeft` performs only the left continuation's domain.
**Benefit:** the environment sees the possible visible futures and not a
secret coin flip. **When to use:** the environment must not choose the branch.

**menu**
Which operations are available **right now**. When `Closed`, `Read` is not on
the menu; when `Opened`, a second `Open` is not. `file_protocol::policy::menu`
and `step_offer` encode that as accept vs refuse.

**offer**
To present an event as something the machine is willing to handle. In the
partial sample, the pure step is an **offer**: it returns `Accepted` or
`Refused`.

**parallel composition (alphabetised)**
Two partial participants, each with an alphabet. An event in both alphabets
is a **rendezvous**: `handoff_step` accepts `Transfer` only when the sender
and the receiver both offer it, both advance, and domain runs sender then
receiver. If either refuses, neither state changes and `HandoffStep::Refused`
has no domain field. An event in one alphabet, such as `Load`, advances only
that participant. **Benefit:** the joint refusal is derived from the
participants' menus. **When to use:** every participant must offer the event.
A single menu cannot require a second party. A state tree's unhandled event
means no node in that one machine took it. An orthogonal container guard is
an outside predicate, not two menus agreeing.

**protocol**
A small conversation ruleset between caller and machine (what you may do in
which state). FileProtocol is a toy file session. Connection is a toy session
hierarchy. The word here is that ruleset.

**self-loop**
A transition that handles an event and stays in the same state. Still an
**accept**. Useful for re-arming timers or recording metrics while the mode
stays put.

**sink**
Where an effect list is delivered. **Dual-sink** means two destinations:
cross-cutting (observability) and domain (machine I/O). A pure step
**declares** the lists. The boundary applies them.

**statechart**
Harel-style extension of FSMs: hierarchy (parent/child states), orthogonal
(concurrent) regions, and related ideas. This sample encodes a few of those
disciplines. It is not an SCXML interpreter.

---

## A–C

**apply_accepted**
Boundary helper for total machines: write the next state, run cross-cutting,
then run domain. Used by `TrafficLight::handle` and by each door region.
Hierarchy uses [`apply_fragments`](#apply_fragments) and assigns the leaf
afterward. The assign order and the per-fragment pairing differ.

**apply_fragments**
Boundary helper for hierarchical machines: for each planned fragment, run
cross-cutting then domain. The caller writes the leaf after the helper
returns. Used by `Connection::handle`.

**apply_offer**
Boundary helper for refuse-capable machines: assign next, run cross-cutting;
on `Accepted` also run domain; on `Refused`, skip domain. Used by in-process
`FileProtocol::offer` and by [`PlayerEngagement`](#playerengagement) (the
closures differ: a live field, or store plus remote deliver). See
[load-store-deliver](#load-store-deliver--inter-proc-engagement).

**apply_refusal**
Boundary helper that runs cross-cutting only. No domain, no state assign.
Used for orthogonal container guards (`DoorSystem::handle` when
`guard_refusal` returns `Some`).

**Arm / Cancel**
Variants of [`TimerIntent`](#timerintent). The pure step **declares** them
inside the domain list. A [`TimerPort`](#timerport) **schedules** them.
Cancel before `CloseSession` is intentional: domain apply walks the list in
order.

**assign**
Writing the machine’s current state after (or around) effect application.
Flat and CSP assign **before** applying effects. Hierarchy applies fragments
**first**, then assigns the leaf.

**automatic transition (ε)**
A step that runs **without** a new external event. Pure code:
`automatic_step(state)` returns `Some(StepResult)` or `None`.
[`drain_automatic`](#drain_automatic) collects those microsteps from the
successor before the boundary applies. Export labels the event column `ε`.

**boundary**
The impure shell around a pure step: apply effects, talk to bags and clocks,
update stored state. Pure steps do not call `apply_cross_cutting`, ports, or
clocks. In each vignette the shell is the parent module (`TrafficLight`,
`FileProtocol`, `Connection`, `DoorSystem`, `PlayerEngagement`, `Handoff`,
`Dispatch`). The pure step lives in `policy` and is not re-exported by the parent.

**bundle (cross-cutting)**
Helpers that build the usual audit / metric / trace list for an accept or
refuse path: `accept_transition_cross_cutting` and `refuse_cross_cutting`,
including machine-specific extras.

**Clock / VirtualClock**
Source of “now” for timers (`timer::VirtualClock`). Tests and demos
**advance** it. Pure steps never read it. Construct `TimerPort::new(clock.share())`
on the boundary so the bag and the clock share one timeline.
`VirtualClock::share` is another handle, not a snapshot. Two engagements may
share a clock. Each still owns its bag.

**connection_step**
`connection::policy::connection_step`: dispatch the event, attach planned
effects, return a [`HierarchyStep`](#hierarchystep). Live `handle` and export
both call it. Export constructs no `Connection`. `Connection::new` runs entry
fragments.

**cross-cutting (CC)**
Effects shared across machines for **observability**: audit log lines, metric
increments, trace spans. The type is `CrossCuttingEffect` (`Audit`, `Metric`,
`Trace`). `apply_cross_cutting` pours them into `CrossCuttingEnv`. Scheduling
is domain, not cross-cutting.

**CSP / partial / offer**
Machine kind where some events may be **refused**. The pure function returns
[`OfferOutcome`](#offeroutcome). Sample: `file_protocol`. `Refused` has no
domain list, so a decline cannot name a file op.

---

## D–F

**domain**
This machine’s private list of **what to do to the world** if the step is
accepted: drive a lamp, open/read/close a file, open a session, arm a timer.
A vignette-local enum, applied only through that vignette’s bag or
`TimerPort`. The domain enum has no cross-cutting variant.

**drain_automatic**
Pure loop in `automatic`: from a start state, keep calling `automatic_step`
until it returns `None`, with a max step count and cycle detection. Returns
`Result<AutomaticDrainResult, DrainFailure>`. The caller applies each
microstep with the normal boundary helper. `Ok` means no eventless edge
remains.

**DrainFailure**
`Bound { steps_taken }` when the cap is hit and an edge remains.
`Cycle { steps_taken }` when a state repeats. `InvalidCap` when the cap is
negative. These are `Err` values. Success has no truncated flag.
`TrafficLight::handle` and `TrafficLight::fire_due_timeouts` return this `Err`.
`handle` applies nothing when the drain fails. `demo_text` returns the same
error. `src/bin/demo.rs` reports it with `expect`.

**dual-sink**
Each pure outcome carries (or may carry) **two** separate lists:

1. **cross-cutting** — observability
2. **domain** — machine I/O / scheduling

Timers and automatic edges still use those two lists. `StepResult` has no
third `timers` field.

**dwell**
TrafficLight policy: when entering Red, Green, or Yellow, cancel any previous
dwell timer, arm a new one, and drive the lamp. When the timer fires, the
light advances. Flash cancels dwell and does not re-arm.

**ε (epsilon)**
Teaching and export name for an eventless automatic transition. See
[automatic transition](#automatic-transition-ε).

**event**
The event enum stored on `TimerIntent::Arm` and returned on
`ScheduledTimeout`. `fire_due_timeouts` re-enters with `timeout.event`.
It is not a label string. Example: `LightEvent::DwellElapsed`.

**export / product evaluation**
Tables and Mermaid built by calling the **pure** step for many state × event
pairs, without bags or clocks. Helpers: `product_evaluate_total`,
`product_evaluate_offer`, `product_evaluate_hierarchy`,
`product_evaluate_automatic`. Machines are listed by hand in
`export_all_document`.

**export_label / label / name**
Stable strings for tables and logs. States and events expose `label()`
(`ConnState` uses `name()`). Domain effects expose `export_label()`.
`TimerIntent::export_label` takes a label function. Vignettes pass
`|event| event.label().to_string()`. The dwell arm stays
`Timer.Arm(light.dwell,30000ms,DwellElapsed)`.

**EffectFragment / FragmentedStepEffects**
In hierarchy, one transition is a **sequence of packages** (exit, transition,
handler domain, enter). Each fragment holds its own cross-cutting and domain
pair, so entering Online can open a session in the same package as its audit
line. Both types live in `hierarchy`.

**DueFireResult**
Inter-proc: one due-timer re-engage (`event` + `EngagementResult`).
`poll_due` already removed the timer. “Fired” means **re-engaged**.
`result.accepted` may be false if state and schedule disagree.

**fire_due_timeouts**
Ask the timer bag what is due and re-enter the normal path with
`timeout.event`. `Connection` calls `handle`. `TrafficLight` calls `handle`
and returns `Result<_, DrainFailure>`. On `Err`, that timeout and every later
due timeout are put back, and the failed `handle` leaves the light unchanged.
Inter-proc: `PlayerEngagement::fire_due_timeouts` calls `engage` on the same
instance and returns a [`DueFireResult`](#duefireresult) per due entry.
Export does not call it.

**flat (total)**
A single-level machine where **every** event is accepted in every state
(a [self-loop](#self-loop) counts). Pure type: [`StepResult`](#stepresult).
Sample: TrafficLight.

---

## G–O

**HandleResult**
Connection-only intermediate in `connection::policy`: the leaf dispatch
before effects are assembled. The shared product type is
[`HierarchyStep`](#hierarchystep).

**hierarchical**
States form a **tree**. Leaving a leaf may exit parents; entering may enter
parents. Planning uses [LCA](#lca-lowest-common-ancestor). Sample:
Connection. Boundary: [`apply_fragments`](#apply_fragments), then assign.

**HierarchyStep**
Pure hierarchy outcome in `hierarchy`: `Handled { next, effects }` or
`Unhandled { effects }`. Peer of `StepResult` and `OfferOutcome`.

**LCA (lowest common ancestor)**
In the state tree, the deepest state that is an ancestor of both the current
leaf and the target leaf. Exit up to that ancestor (exclusive), then enter
down the other branch. `common_prefix_length` measures the shared prefix.
Enum equality stands in for the Kotlin sample’s reference identity.
Same-parent moves skip parent exit/enter, so an Online watchdog stays armed
across Idle ↔ Transferring.

**microstep**
One automatic pure step (one hop of [`drain_automatic`](#drain_automatic)).
Applied like a normal step after the external event has already been applied.

**OfferOutcome**
Pure result for partial machines, in `effect`:

- `Accepted { next, cross_cutting, domain }` — take the event; domain I/O is allowed
- `Refused { reason, next, cross_cutting }` — decline; **no domain field**

**orthogonal**
Two machines that run **together** as regions of one system. Sample:
DoorSystem = Latch ∥ Swing. The **container** may still refuse a combination
that is illegal as a whole ([guard](#guard)).

---

## P–S

**plan_transition**
Pure hierarchy planner in `hierarchy`: paths, LCA, and the ordered exit /
transition / enter fragments for a leaf change. Vignettes pass their own
`parent_of`, `name_of`, enter, and exit closures. There is no state trait.

**PlayerEngagement**
Inter-proc engagement boundary (**one session per instance**): load → pure
`player::policy::step_offer` → `apply_offer` (assign = `store.store`, domain
= thin-player commands + timers). `session_id` is instance identity. Isolation
means a separate store, command bag, and timer bag. See
[load-store-deliver](#load-store-deliver--inter-proc-engagement).

**poll_due**
On `TimerPort`: return timers whose deadline has passed, remove them from the
pending set, and return. It does not call `handle` or `engage`.

**port / bag**
The boundary value that **performs** domain intents. This crate uses
[`RecordingBag`](#recordingbag) by value. `ConnectionPort` is a small struct
that owns a session bag plus a heartbeat counter. When one step lists both
“drive lamp” and “arm timer,” the apply closure fans out to the bag and the
`TimerPort` in list order. There is no port trait.

**pure step**
A function of state (and usually event) that returns dual-sink data only.
No logs, no bags, no clocks, no sleep. The `policy` module of each vignette
holds these functions.

**RecordingBag**
`bag::RecordingBag<T>`: `record`, `items`, `clear`. A vignette owns one.
There is no base class to subclass and no port trait. A product pastes the
bag, or replaces `record` with a real write.

**refuse**
Decline an event. Audit, metric, and trace may still run. Domain I/O does
not. Types: `OfferOutcome::Refused`, hierarchy `Unhandled`, or
`apply_refusal` for container guards. Inter-proc refuse delivers no
thin-player commands. The self-successor is still stored.

**SessionStore**
Inter-proc stand-in for external session persistence: `load` / `store` of
pure state `S`. One holder per engagement. It replaces a live `state` field.

**StepResult**
Pure result for total machines: `next`, `cross_cutting`, and `domain`.
Always accepted by type. An empty domain list is still an accept.

---

## T–Z

**TimerIntent**
Pure scheduling request: `Arm { id, delay_ms, event }` or `Cancel { id }`.
`event` is the vignette event enum. `id` is a `String`. Stored in the
**domain** list. Applied by [`TimerPort`](#timerport).

**TimerPort**
Boundary schedule bag: pending timers, an injected `VirtualClock`, `apply` /
`apply_all` for Arm/Cancel, and `poll_due` for due work. One bag per live
machine or per engagement instance.

**vignette**
One teaching machine and its module: `traffic`, `file_protocol`, `connection`,
`door` (in-process), `player` (load-store-deliver). Each has a `policy`
submodule for the pure step and a parent for the live shell. Shared machinery
is `effect`, `boundary`, `hierarchy`, `timer`, `automatic`, `bag`, `log`, and
`export_doc`.

**watchdog**
A timer that means “if nothing healthy happens in time, fail.” Connection
arms one when entering Online and cancels it when leaving Online. Heartbeats
do not reset that deadline. The deadline is absolute from Online enter.

---

### load-store-deliver / inter-proc engagement

Boundary style for **stateless** hosts: load pure `S` → pure step →
[`apply_offer`](#apply_offer) with assign = persist and domain = remote
thin-player commands plus a boundary-owned timer bag. **One session per
engagement instance.** Sample: `player::PlayerEngagement`. Full contrast:
[in-process-vs-interproc.md](in-process-vs-interproc.md).

## Outcome shapes (quick map)

| Kind | Pure type | Boundary | Engagement in plain language |
|------|-----------|----------|------------------------------|
| Total flat | `StepResult` | `apply_accepted` | Every known event is always handled |
| Partial / CSP | `OfferOutcome` | `apply_offer` | The event is on the menu, or it is refused |
| Partial / inter-proc | `OfferOutcome` | `apply_offer` (store + remote) | Same helper; remote deliver + external store |
| Hierarchical | `HierarchyStep` | `apply_fragments`, then assign | Handled or unhandled, with parent exit/enter |
| Orthogonal region | `StepResult` | `apply_accepted` | Total inside each region |
| Orthogonal guard | `Option` of a refuse CC list | `apply_refusal` | The whole system says no, cross-cutting only |
| Parallel | `HandoffStep` | assign participants that took the event; `apply_refusal` on refuse | Shared event only when both offer it; private event advances one side |
| Hiding / internal | `DispatchStep` | refuse concealed names; keep every continuation | Concealed sync runs by itself; the caller does not pick the branch |
| Timers / ε | same as host kind | multi-bag apply, or drain the successor before apply | When steps run, not a separate accept/refuse kind |

Full prose: [README — Total vs partial](../README.md#total-vs-partial-the-main-fork).
In-process vs inter-proc: [in-process-vs-interproc.md](in-process-vs-interproc.md).

---

## See also

- [README](../README.md) — kinds, dual-sink rules, module map
- [origins-and-sources.md](origins-and-sources.md) — provenance and concept sources
- [authoring-guide.md](authoring-guide.md) — checklist and recipes
- [timers-and-automatic.md](timers-and-automatic.md) — dwell, watchdog, Flash ε
- [in-process-vs-interproc.md](in-process-vs-interproc.md) — live field vs stateless boundaries
- [machine-examples-visual.html](machine-examples-visual.html) — structural diagrams
- [export.md](../export.md) — generated product tables
