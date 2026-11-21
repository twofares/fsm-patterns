# Timers and automatic (ε) transitions — as-built how-to

How delayed events and eventless completion work in this crate.
Overview: [README](../README.md). Terms: [glossary.md](glossary.md).
General authoring: [authoring-guide.md](authoring-guide.md).
Inter-proc timers: [in-process-vs-interproc.md](in-process-vs-interproc.md).

Timers and automatic transitions **extend** dual-sink pure steps. They do not
add a third list on `StepResult`, `OfferOutcome`, or `HierarchyStep`. This is
not an SCXML interpreter.

This doc’s recipes are the **in-process** `TimerPort` plus live
`fire_due_timeouts`. `PlayerEngagement` uses the same `TimerPort` and
`VirtualClock`, owned by the engagement. Multi-session means N engagements
(each with its own bag; a `VirtualClock` may be shared). See `player` and the
inter-proc doc.

---

## Concepts

| Concept | Pure layer | Boundary layer |
|---------|------------|----------------|
| **Delayed send** | Domain wraps `TimerIntent::Arm` / `Cancel` | `TimerPort` + `VirtualClock` schedule; timeouts re-enter as events |
| **Eventless / completion** | `automatic_step(state) -> Option<StepResult>` (`None` = no edge) | `drain_automatic` on the successor before apply. On `Ok`, apply the external step, then each microstep. On `Err`, apply nothing |

**Where intents live:** the domain list. `CrossCuttingEffect` is observability
(audit / metric / trace). Scheduling mutates a bag and later injects events.

---

## Shared APIs

| API | File |
|-----|------|
| `TimerIntent::Arm { id, delay_ms, event }` / `Cancel { id }` | `src/effect.rs` |
| `export_label(\|event\| event.label().to_string())` → `Timer.Arm(...)` / `Timer.Cancel(...)` | same |
| `VirtualClock`, `TimerPort<E>`, `ScheduledTimeout<E>` (`event: E`) | `src/timer.rs` |
| `TimerPort::apply` / `apply_all` / `poll_due` / `pending` / `put_back` | same |
| `drain_automatic`, `AutomaticDrainResult`, `DrainFailure`, `DEFAULT_MAX_MICROSTEPS` (32) | `src/automatic.rs` |
| `product_evaluate_automatic` | `src/export_doc.rs` |

`poll_due` returns due entries sorted by `(due_at_ms, id)`, removes them from
pending, and does not call `handle` or `engage`.

`drain_automatic` returns `Ok(AutomaticDrainResult)` only when no eventless
edge remains. `DrainFailure::Bound` and `DrainFailure::Cycle` are different
errors. `InvalidCap` covers a negative cap. Success has no truncated flag.

---

## Recipe: timers on a total flat machine (TrafficLight)

**Reference:** `src/traffic/policy.rs`, `src/traffic/mod.rs`.

1. A timeout event with a stable `label()` (`LightEvent::DwellElapsed`).
2. Domain variant: `LightEffect::Timer(TimerIntent)`.
3. Pure `step` **declares** Cancel, Arm, and `DriveLamp`. It never touches
   `TimerPort` or a clock.
4. Arm with `event: LightEvent::DwellElapsed`.
5. `poll_due` returns that enum on `ScheduledTimeout::event`. There is no key mapper.
6. The live struct owns `clock: VirtualClock` and
   `timers: TimerPort<LightEvent>::new(clock.share())`.
7. `apply_domain_light` applies each intent in order. Timer variants call
   `timers.apply`.
8. `TrafficLight::handle` returns `Result<LightState, DrainFailure>`. It drains
   ε from the successor before `apply_accepted`. `Err` leaves the light unchanged.
9. Client or test: `clock.advance(ms)` → `fire_due_timeouts()?` (or `poll_due`
   then `handle(timeout.event)`).
10. Export includes the timeout event in the state × event product. Timer
    labels come from `export_label(|event| event.label().to_string())`.
    The dwell arm stays `Timer.Arm(light.dwell,30000ms,DwellElapsed)`.
    Evaluators do not own a clock.

### Dwell policy (as-built)

| Path | Domain (order matters) |
|------|------------------------|
| Enter Red / Green / Yellow | `Cancel(light.dwell)` → `Arm(...)` → `DriveLamp` |
| Enter Flash (Emergency, or a Flash self-loop) | `Cancel` → `DriveLamp(Flash)` — Flash does not arm |
| Construction | `TrafficLight::new` starts at Red and does not arm. The first accepted step arms the next color. |

Constants: `LIGHT_DWELL_ID`, `DWELL_RED_MS`, `DWELL_GREEN_MS`, `DWELL_YELLOW_MS`.

Cancel dwell on every path into Flash, so a stale `DwellElapsed` does not
fire later.

---

## Recipe: hierarchical cancel-on-exit (Connection watchdog)

**Reference:** `src/connection/policy.rs`, `src/connection/mod.rs`.

1. Domain variant: `ConnectionEffect::Timer(TimerIntent)`.
2. Online **enter** domain, in order: `OpenSession`, then
   `Arm { id: CONNECTION_WATCHDOG_ID, delay_ms: CONNECTION_WATCHDOG_MS, event: ConnEvent::WatchdogTimeout }`.
3. Online **exit** domain, in order: `Cancel` then `CloseSession`. Cancel
   first is load-bearing because apply walks the list in order.
4. `plan_transition` omits Online exit/enter on Idle ↔ Transferring, so the
   watchdog stays armed.
5. `WatchdogTimeout` is handled at Online and goes to `Offline` (it bubbles
   from the leaves).
6. Heartbeat domain is `IncHeartbeat` only. It does not re-arm. The deadline
   is absolute from Online enter.
7. `Connection::new` runs entry fragments for the initial path (Offline has
   no timer). `handle` uses the same multi-port closure. The struct owns the
   clock; the bag is `TimerPort::new(clock.share())`.
8. `Connection::fire_due_timeouts`: `poll_due` → `timeout.event` → `handle`.
9. Export includes `WatchdogTimeout`. Product labels include `Timer.Arm` /
   `Timer.Cancel` from pure `connection_step`.

---

## Recipe: automatic completion (TrafficLight Flash → Red)

**Reference:** `traffic::policy::automatic_step`, `TrafficLight::handle`.

1. `LightState::Flash` is in the closed set, so the total product stays exhaustive.
2. `automatic_step(Flash)` returns `Some(StepResult)` to Red. The event label
   in the audit line is `ε`. Domain is Cancel + Arm(Red) + `DriveLamp`.
   Red, Green, and Yellow return `None`.
3. `step` still covers Flash × every event (self-loops are fine).
4. `handle` returns `Result<LightState, DrainFailure>`. It runs

   ```text
   drain_automatic(successor, automatic_step, |micro| micro.next, true, DEFAULT_MAX_MICROSTEPS)
   ```

   before any `apply_accepted`. On `Ok` it applies the external step, then
   each microstep. On `Err` the light is unchanged.
5. The default cap is 32. Cycle detection is on. `Err` is
   `DrainFailure::Bound` or `DrainFailure::Cycle`. There is no soft truncated
   success. `demo_text` returns that `Result`. `src/bin/demo.rs` reports a
   broken policy with `expect`.
6. Export: Flash is in the state list, and `product_evaluate_automatic`
   supplies the ε row. Export does not call `drain_automatic`.

```text
external event → drain_automatic on the successor (pure)
              → on Err: light unchanged
              → on Ok: apply_accepted external step
              → apply_accepted each microstep
```

---

## Armed event

`TimerIntent::Arm` stores the event enum, not a label string. `id` stays a `String`.

| Rule | Detail |
|------|--------|
| Arm | `TimerIntent::Arm { id, delay_ms, event }` |
| Due entry | `ScheduledTimeout.event` is that same value |
| Re-entry | `fire_due_timeouts` passes `timeout.event` to `handle` or `engage` |
| Export | `TimerIntent::export_label` takes a label function. Vignettes pass `\|event\| event.label().to_string()`. The dwell arm stays `Timer.Arm(light.dwell,30000ms,DwellElapsed)`. |

---

## Client / demo drain

`TrafficLight::fire_due_timeouts` returns `Result<Vec<LightEvent>, DrainFailure>`.
`poll_due` removes every currently due timer first. If `handle` returns `Err`,
that timeout and every later due timeout are put back into the bag, then the
error is returned. The failed `handle` did not apply.

```rust
pub fn fire_due_timeouts(&mut self) -> Result<Vec<LightEvent>, DrainFailure> {
    let mut due = self.timers.poll_due().into_iter();
    let mut fired = Vec::new();
    while let Some(timeout) = due.next() {
        let event = timeout.event;
        if let Err(err) = self.handle(event) {
            self.timers.put_back(std::iter::once(timeout).chain(due));
            return Err(err);
        }
        fired.push(event);
    }
    Ok(fired)
}
```

`Connection::fire_due_timeouts` returns `Vec<ConnEvent>` and calls
`handle(timeout.event)`. `PlayerEngagement::fire_due_timeouts` returns
`Vec<DueFireResult>` and calls `engage(timeout.event)` on that same instance.
Neither returns `DrainFailure`.

`demo_text` returns `Result<String, DrainFailure>`. Tests and the demo advance
the virtual clock, then fire:

```rust
light.clock.advance(DWELL_GREEN_MS);
let _fired = light.fire_due_timeouts()?;
```

Tests do not sleep to wait for a timeout.

---

## Must / must not (timers and ε)

| Must | Must not |
|------|----------|
| Declare Arm/Cancel in the domain list | A clock, a `TimerPort`, or `thread::sleep` in a pure step |
| Own `TimerPort::new(clock.share())` next to the clock | A bag constructed against a different clock than the one tests advance |
| Apply timer intents inline, in domain list order | Batch every timer after the rest of the domain (that splits Cancel from CloseSession) |
| One domain list fanning out to N bags | A `timers` field on `StepResult`, or a `CrossCuttingEffect` timer variant |
| Cancel on Emergency and on Online exit | An armed timer left behind on those paths |
| Pure `automatic_step`, exported with `product_evaluate_automatic` | `drain_automatic` or a clock inside product export |
| `Err` on bound or cycle | A success value that means the drain stopped early |

---

## Out of scope (this sample)

A full SCXML run-to-completion interpreter, shallow or deep history,
deferred-event queues, orthogonal completion (`done.state.*` / all regions
done), an automatic drain on Connection, and a Heartbeat that re-arms the
Online watchdog.

---

## See also

- [README](../README.md)
- [glossary.md](glossary.md)
- [origins-and-sources.md](origins-and-sources.md) — SCXML/UML motivation vs this encoding
- [authoring-guide.md](authoring-guide.md)
- Code: `src/traffic/`, `src/connection/`, `src/timer.rs`, `src/automatic.rs`
