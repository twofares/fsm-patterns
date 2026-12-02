# Authoring guide — as-built dual-sink machines

Detailed how-to for extending this crate. High-level orientation lives in the
[README](../README.md). Term definitions: [glossary.md](glossary.md).
Timers and automatic transitions: [timers-and-automatic.md](timers-and-automatic.md).
In-process vs inter-proc boundaries: [in-process-vs-interproc.md](in-process-vs-interproc.md).

**Default in this guide:** an in-process struct with a live state field, calling
`boundary::apply_*`. For stateless load → step → store → remote deliver, see
the inter-proc section and the `player` module.

Each vignette is a parent file plus a `policy` submodule (`traffic.rs` and
`traffic/policy.rs`). Pure steps and domain enums live in `policy`.
The live machine stays in the parent file and does not re-export the policy step.
Call `hierarchy::path_from_root`, `plan_transition`, and
`dispatch_with_delegation` from `policy` (or from init). Do not add thin
re-exports of those helpers on the parent module.

---

## Shared surfaces (as-built)

| Concern | Module / API |
|---------|----------------|
| Pure total outcome | `effect::StepResult` |
| Pure partial outcome | `effect::OfferOutcome` (`Accepted` / `Refused`) |
| Pure hierarchy outcome | `hierarchy::HierarchyStep`; vignette `connection::policy::connection_step` |
| CC families + env | `effect::CrossCuttingEffect`, `CrossCuttingEnv`, `apply_cross_cutting` |
| Accept / refuse list builders | `effect::accept_transition_cross_cutting`, `refuse_cross_cutting` |
| Boundary apply | `boundary::apply_accepted`, `apply_offer`, `apply_refusal`, `apply_fragments` |
| Hierarchy structure | `hierarchy::path_from_root`, `common_prefix_length`, `plan_transition`, `dispatch_with_delegation` |
| Fragments | `hierarchy::EffectFragment`, `FragmentedStepEffects` |
| List recording | `bag::RecordingBag<T>` — own one; there is no port trait |
| Inter-proc engagement | `player::PlayerEngagement`, `SessionStore`, `ThinPlayerCommand` |
| Product export | `export_doc::product_evaluate_total` / `_offer` / `_hierarchy` / `_automatic`; `export_all_document` |
| Parallel composition | `handoff::policy::handoff_step` → `HandoffStep`; live `Handoff::offer` |
| Hiding / internal events | `dispatch::policy::external_step` → `DispatchStep`; live `Dispatch::offer` |
| Tests | `#[cfg(test)]` next to the pure step and next to the live shell |

---

## Checklist — any machine

1. `Copy` **state** and **event** enums with `label()` (`ConnState` uses `name()`).
2. Machine-local **domain enum** (if there is I/O) with `export_label()`.
   No `CrossCuttingEffect` variant inside it.
3. A domain **bag** or deliver function, plus `apply_domain_*`. That function
   is the only place that performs the intents.
4. A **pure** step in `policy`, matching the kind below. It takes and returns
   data. It does not take `CrossCuttingEnv`, a bag, or a `VirtualClock`.
5. **Boundary** in the parent module:
   - **In-process:** `apply_accepted`, `apply_offer`, `apply_refusal`, or
     `apply_fragments`, matching the kind.
   - **Inter-proc:** the same `apply_offer`, with assign = store and domain =
     remote commands + timers. See [Inter-proc](#inter-proc--stateless-copy-player).
6. Cross-cutting via `accept_transition_cross_cutting` / `refuse_cross_cutting`
   **with machine-specific extras** and an intentional `trace_detail`.
7. **Export:** explicit state and event lists, a product helper, optional
   Mermaid. Call the pure step. Do not construct `Connection` for export
   (`Connection::new` applies entry fragments). A boundary-only inter-proc
   vignette may skip a product table. Player, Handoff, and Dispatch do.
   Leave them out of `export_all_document` so the Kotlin row lock stays intact.
8. **Tests:** pure-API rows match export rows when the machine is exported;
   refuse carries no domain; `handle` / `offer` / `engage` mutates the env
   and the bag; the step stays free of those values.

---

## Total flat (copy TrafficLight)

**Engagement:** every known event is accepted. Staying put counts. Use
[partial](#refuse-capable--csp-copy-fileprotocol) when some operations must be
declined. Teaching contrast:
[README — Total vs partial](../README.md#total-vs-partial-the-main-fork).

**Files:** `src/traffic/policy.rs` (`step`, `automatic_step`, `LightEffect`),
`src/traffic.rs` (`TrafficLight`).

1. `step(state, event) -> StepResult` with `accept_transition_cross_cutting`
   plus extras, and a domain list.
2. Boundary: `apply_accepted(result, env, port, apply_domain, assign)`.
3. Timers: the struct owns `clock` and `timers: TimerPort::new(clock.share())`.
   The domain closure is `|domain, lamp| apply_domain_light(domain, lamp, timers)`.
   Assign is `|next| *state = *next`.
4. `TrafficLight::handle` returns `Result<LightState, DrainFailure>`. Drain ε
   from the external successor with `drain_automatic` before any apply. On
   `Ok`, `apply_accepted` the external step, then each microstep. `Err` leaves
   the light unchanged. `fire_due_timeouts` returns the same `Result`. See
   [timers-and-automatic.md](timers-and-automatic.md).
5. Export: `product_evaluate_total`, `export_traffic_light`, and a slot in
   `export_all_document`.

```text
pure step → assign next → apply_cross_cutting → apply_domain
```

---

## Refuse-capable / CSP (copy FileProtocol)

**Engagement:** some events are refused. That is a **menu** of legal
operations, or a small **protocol** (open, then read or close). Domain I/O
exists only on `Accepted`. `Refused` has no domain field.

**Files:** `src/file_protocol/policy.rs`, `src/file_protocol.rs`.

1. `step_offer(state, event) -> OfferOutcome`. Match `Accepted` and `Refused`.
2. Refuse via `refuse_cross_cutting` (metric + trace + audit). Accept extras
   include the machine metric (for example `csp.accept`).
3. Boundary: `FileProtocol::offer` calls `apply_offer`. Domain runs only on
   `Accepted`.
4. Export: `product_evaluate_offer`.

---

## Hierarchical (copy Connection, not TrafficLight)

**Files:** `src/connection/policy.rs`, `src/connection.rs`.

1. Leaves plus `parent_of`. Pure `on_event` returns a vignette-local
   `HandleResult`.
2. Pure `enter_effects` / `exit_effects`. `declared_effects`:
   - real leaf change → `hierarchy::plan_transition` with `ConnState` closures
   - same-leaf handled → one accept fragment, a machine metric, and handler domain
   - unhandled → `refuse_cross_cutting` with `trace_detail` = `event.label()`
3. Pure fuse: `connection_step` = dispatch + `declared_effects` → `HierarchyStep`.
   Live `handle` and export share that function.
4. Boundary: **`apply_fragments`, then assign** if the leaf changed.
   `Connection::handle` does not call `apply_accepted`.
5. The struct owns `clock` and `TimerPort::new(clock.share())`. The domain
   closure closes over `port` and `timers`.
6. `Connection::new` / `with_initial` runs entry fragments for the initial
   path. Export calls `connection_step` and does not construct `Connection`.
7. Export: `product_evaluate_hierarchy` with `|leaf, event| connection_step(*leaf, *event)`.

```text
pure plan → for each fragment (CC → domain) → assign leaf
```

Connection-local only: `HandleResult`, `declared_effects`, `on_event`,
heartbeat / same-leaf metrics, enter/exit domain payloads. Structural
dispatch is `hierarchy::dispatch_with_delegation`, bound once as
`dispatch_connection` inside `policy`.

---

## Orthogonal (copy DoorSystem)

**Files:** `src/door/policy.rs`, `src/door.rs`.

1. Regions use the total-flat recipe (`latch_step`, `swing_step`) and
   `apply_accepted`.
2. Container guards: `guard_refusal` returns `Option` of a cross-cutting list,
   `None` when the event is legal. The shipped guards are Open while Locked,
   and Lock while the swing is Open. `Some` goes through **`apply_refusal`**.
   The region step does not run. No actuator, no assign.
3. One `CrossCuttingEnv` and one `RecordingBag<DoorActuator>` serve both
   regions.
4. `DoorEvent` wraps the region-specific `LatchEvent` and `SwingEvent` types;
   its labels remain `Unlock`, `Lock`, `Open`, and `Close`.
5. Export composes the region tables in `export_door_system`. It is not a
   full product of concurrent configurations.

---

## Inter-proc / stateless (copy Player)

**Engagement instance:** no live `state` field. **One session per**
`PlayerEngagement`. Each `engage` loads pure state, runs pure `step_offer`,
then **`apply_offer`** with assign = persist and domain = thin-player
commands (Play / Pause / Unpause / Next) plus the engagement’s `TimerPort`.
The story is “server brain + device.” There is no network stack. A
multi-session demo constructs **N** engagements (each owns store, commands,
timers, and cross-cutting; they may share a `VirtualClock`). Full contrast:
[in-process-vs-interproc.md](in-process-vs-interproc.md).

**Files:** `src/player/policy.rs`, `src/player.rs`.

1. Pure partial machine: `step_offer(state, event) -> OfferOutcome`.
2. Domain: `PlayerEffect::Remote(ThinPlayerCommand)` and
   `PlayerEffect::Timer(TimerIntent)`.
3. Boundary calls `apply_offer`:
   - `store.load` (missing → `Idle`) → pure step
   - `assign = |next| store.store(*next)`
   - `apply_domain` closes over the command bag and `TimerPort`
     (`apply_domain_player`)
   - refuse stores the self-successor, emits cross-cutting, and delivers nothing
4. Timers: Arm/Cancel go to the engagement’s `TimerPort<PlayerEvent>`.
   `TimerIntent::Arm` stores `event: PlayerEvent::TrackEnded`. Due work is
   `poll_due` → `timeout.event` → **`engage` on the same instance**.
5. Tests sit on `policy` (menu and pure step) and on `PlayerEngagement`
   (load, store, deliver, due, two instances).
6. Export is optional. This vignette has no product table.

```text
load S → pure step_offer → apply_offer(assign=store, domain=commands+timers)
```

The same boundary pattern works over `file_protocol::policy::step_offer` or
`traffic::policy::step`. The music player exists so the thin command set is
obvious.

---

## Domain bags

Bags are **vignette-local**. `apply_domain_*` stays next to the domain enum.

Own a `RecordingBag<Op>`. Do not introduce a port trait or a class hierarchy.

```rust
pub struct MyPort {
    pub ops: RecordingBag<MyOp>,
}

impl MyPort {
    pub fn snapshot(&self) -> String {
        format!("ops={}", self.ops.len())
    }
}
```

A vignette may also own the bag directly (`TrafficLight.lamp`,
`DoorSystem.actuators`, `PlayerEngagement.commands`). Extra fields, such as
`ConnectionPort.heartbeats`, live on the same struct as the bag. There is no
shared apply engine beyond the `apply_*` helpers. The domain closure is a
plain `match` on the intent enum, in list order.

---

## Manual export registration

Export discovery is **manual**. After `export_my_machine` / `evaluate_my_machine`:

1. Add the product evaluation in `src/export_doc.rs` (or call the existing
   `product_evaluate_*` helper from there).
2. Add `export_my_machine()`.
3. Append it to the list inside **`export_all_document`**.

```rust
let parts = [
    export_traffic_light(),
    export_file_protocol(),
    export_connection(),
    export_door_system(),
    // export_my_machine(),
];
```

Regenerate the committed artifact from this directory:

```bash
cargo run --quiet --bin export > export.md
```

Product evaluators call pure functions. They do not construct `Connection`
(init applies entry). They do not advance clocks or call `poll_due`.

---

## Parallel composition (copy Handoff)

**Benefit:** a shared event is a rendezvous. It is accepted only when every
participant whose alphabet contains it currently offers it. Both participants
then advance, and domain runs in a fixed order (sender, then receiver). If
either refuses, neither state changes and there is no domain list. An event in
only one alphabet advances that participant alone.

**When to use:** every participant must offer the event. A single menu
(FileProtocol) has one acceptance set and cannot require a second party. A
state tree (Connection) bubbles inside one machine; unhandled means no node
took the event, which is a different fact from "the other party refused." An
orthogonal container guard (DoorSystem) is an outside predicate on two
regions. The latch does not offer `Open`, and the guard is not derived from
two menus.

**Files:** `src/handoff/policy.rs`, `src/handoff.rs`.

1. Give each participant a state enum, an alphabet, and an offer function that
   returns `Some((next, domain))` or `None`.
2. `handoff_step` matches alphabet membership. Shared and both offer →
   `Accepted` with `Participation::Shared` and sender domain then receiver
   domain. Shared and either misses → `Refused` with no domain field. Private
   and that side offers → `Accepted` with only that side's domain.
3. Boundary: `Handoff::offer` applies cross-cutting, assigns only the
   participants named by `Participation`, and runs `apply_domain_handoff` on
   accept. Refusal goes through `apply_refusal` and assigns nothing.
4. No product table. The Kotlin export oracle locks the pre-existing rows.

```text
pure handoff_step → assign participants that took the event → cross-cutting → domain
shared refusal → cross-cutting only
```

---

## Hiding (copy Dispatch)

**Benefit:** concealed events run automatically and are invisible. The caller
cannot engage a concealed name, and cannot block it to keep the pre-hidden
state. Events outside the hidden set stay externally offerable. After the
concealed step the external menu is the post-step menu, and the concealed
name is not an external transition.

**When to use:** internal wiring must proceed without the environment seeing
it or blocking it. This is where a deterministic network becomes
nondeterministic. Before hiding, `parallel_step` on `RouteLeft` selects the
left branch. After hiding, `external_step` refuses that name.

**Files:** `src/dispatch/policy.rs`, `src/dispatch.rs`.

1. Mark the synchronizing names with `concealed_events`.
2. `external_step` refuses a concealed name before the parallel rule runs, so
   the refusal has no domain field and no transition audit.
3. A visible accept runs `parallel_step`, then one concealed step. Every
   enabled hidden event becomes its own continuation. The pre-hidden state is
   not a result when a hidden event is enabled.
4. `Dispatch::offer` uses `apply_refusal` for a concealed name and leaves the
   worlds unchanged.

---

## Internal events (copy Dispatch)

**Benefit:** the composition can change what it offers with no further
external event. Hiding the events that arbitrate between two visible
continuations leaves both continuations observable. The caller cannot force a
branch by offering a hidden event. Taking one visible continuation performs
only that continuation's domain.

**When to use:** the environment must not choose the branch. Return the set of
continuations. Do not collapse the choice to one successor.

**Same files as hiding.** `Submit` from idle is ingress-only and performs
`AcceptJob`. The concealed step then yields `[AckLeft]` and `[AckRight]`.
`AckLeft` performs `MarkLeft`, `DispatchLeft`, `ConfirmLeft`, and `ClearLeft`.
The right branch's intents are not performed.

```text
visible offer → if concealed, refuse
             → else parallel step, then every one-step hidden successor
later visible offer → perform that continuation's concealed domain, then the offer's domain
```

---

## Cross-cutting bundles

Always pass machine-specific extras:

```rust
accept_transition_cross_cutting(
    "TrafficLight",
    state.label(),
    event.label(),
    next.label(),
    vec![metric_inc("light.ticks")],
);

refuse_cross_cutting(
    "FileProtocol",
    state.label(),
    event.label(),
    "not in menu",
    "csp.refuse",
    "csp.refuse",
    &reason, // Connection passes event.label() instead; pick one on purpose
);
```

---

## See also

- [README](../README.md) — teaching overview
- [glossary.md](glossary.md) — as-built terms
- [origins-and-sources.md](origins-and-sources.md) — provenance and concept sources
- [timers-and-automatic.md](timers-and-automatic.md) — timers and ε
- [in-process-vs-interproc.md](in-process-vs-interproc.md) — live field vs stateless boundaries
- [machine-examples-visual.html](machine-examples-visual.html) — structural diagrams
- [export.md](../export.md) — generated tables
