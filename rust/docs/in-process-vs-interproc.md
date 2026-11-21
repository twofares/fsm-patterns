# In-process vs inter-proc / stateless boundaries

This crate teaches **two boundary styles** that share the same pure dual-sink
steps **and** the same `apply_offer` / `apply_accepted` / `apply_fragments`
helpers. The difference is **what the assign and domain closures close over**.

| Style | Modules | Ownership of state | Domain apply |
|-------|---------|--------------------|--------------|
| **In-process** | `traffic`, `file_protocol`, `connection`, `door`, plus `boundary` / `timer` / `automatic` | A live field on the struct (`state`, `latch` / `swing`) | Same-stack bags and `TimerPort` via `apply_accepted`, `apply_offer`, or `apply_fragments` |
| **Inter-proc / stateless** | `player` | [`SessionStore`](../src/player/mod.rs) `load` / `store` | [`ThinPlayerCommand`](../src/player/policy.rs) recorded on a bag, plus a boundary-owned [`TimerPort`](../src/timer.rs), via the **same** `apply_offer` |

High-level overview: [README](../README.md). Authoring: [authoring-guide.md](authoring-guide.md).
Timers (in-process): [timers-and-automatic.md](timers-and-automatic.md).

The Kotlin sample put these styles in packages named `flat`, `csp`, `gof`,
`orthogonal`, `machine`, and `interproc`. This port uses the module names above.
The engagement type is `PlayerEngagement`.

---

## What stays the same

Pure declare surfaces re-run on any stored `S`:

| Concern | Same API / rule |
|---------|-----------------|
| Total flat | `step(state, event) -> StepResult { next, cross_cutting, domain }` |
| Partial / CSP | `step_offer -> OfferOutcome` — `Accepted` has domain; **`Refused` has no domain** |
| Hierarchical | `connection_step(leaf, event) -> HierarchyStep` |
| Timers | `TimerIntent::Arm` / `Cancel` inside domain lists |
| Automatic (ε) | `automatic_step` + `drain_automatic` (an extension of the host kind) |
| Dual-sink | Cross-cutting = observability; domain = the machine-local intent enum |
| Refuse hygiene | Domain I/O is absent from `Refused` and from `apply_refusal` |
| Apply helpers | `apply_accepted` / `apply_offer` / `apply_fragments` — the order is the same |
| Export | Product tables from pure steps only |

The control core stays pure. Load, store, delivery, and who owns the schedule
are boundary closures passed into the shared helpers.

---

## What differs

| Concern | In-process | Inter-proc / stateless |
|---------|------------|------------------------|
| State | `TrafficLight.state`, `FileProtocol.state`, `Connection.state`, `DoorSystem` latch and swing | Load `S` from the store → pure step → **persist** `next` |
| Assign binding | `\|next\| *state = *next` inside `apply_offer` / `apply_accepted` | `\|next\| store.store(*next)` (one store per engagement) |
| Domain binding | A co-located `RecordingBag` (lamp, file ops, actuators) or `ConnectionPort` | Deliver ordered domain as thin-player commands, and apply timers on the engagement’s `TimerPort` |
| Shared apply helpers | `boundary::apply_accepted`, `apply_offer`, `apply_fragments` | The **same** `apply_offer`, with different closures |
| Cross-cutting | `CrossCuttingEnv` on the live machine | Still applied on the engagement (the “brain”). Commands on the thin-player bag are domain, not cross-cutting |
| Timers | `TimerPort::new(clock.share())` on the live struct; `fire_due_timeouts` → `handle` | The engagement owns the `TimerPort`. Due work re-enters via `engage` on that same instance. Multi-session = **N engagements** (each owns its bag; they may share a `VirtualClock`) |
| Automatic drain | `TrafficLight::handle` drains ε microsteps before it returns | The player vignette does not drain ε. The same pure drain applies; each microstep would be its own persist and deliver |
| Multi-session | One live instance | **One session per engagement.** A multi-session demo constructs **N** instances |
| Process model | One process | A teaching picture of a server brain and a thin device. No sockets |

### Mapping table

| In-process piece | Inter-proc replacement |
|------------------|------------------------|
| Live struct + `state` field | `SessionStore` (one holder per engagement) |
| `apply_offer`: assign → CC → domain | Same `apply_offer`; assign = store, domain = commands + timers |
| Vignette `RecordingBag` / `apply_domain_*` | `RecordingBag<ThinPlayerCommand>` + `apply_domain_player` |
| `TimerPort` + `VirtualClock` on the live struct | The same types, owned by the engagement |
| `fire_due_timeouts` → `handle` | `PlayerEngagement::fire_due_timeouts` → `engage` |
| Domain list on accept | Delivered payload (ordered commands + schedule intents) |
| Refuse path | No command delivery. `apply_offer` skips domain. The self-successor is still stored |

---

## When to use each

**In-process** — the default for the classical FSM / statechart / CSP lessons:

- One struct owns the mode, the bags, and the timers
- The lesson is the same-stack apply order in `boundary`
- Demos and most tests (`demo`, `TrafficLight::handle`, and the rest)

**Inter-proc / stateless** — when control must re-run without a live mode field:

- Session state lives in external storage (here, an in-memory holder)
- Domain work is remote and must not run on refuse
- Timers are scheduled outside the request and re-enter as ordinary events
- Several sessions means several engagements (each with its own store, command bag, timers, and cross-cutting)

Pure `step` / `step_offer` can be tested with neither boundary.

---

## How the player relates to the in-process vignettes

| In-process | Inter-proc counterpart |
|------------|------------------------|
| `file_protocol::policy::step_offer` — partial menu, refuse without domain | `player::policy::step_offer` — the same `OfferOutcome` shape. Pause while idle refuses and delivers nothing |
| `traffic` — dwell `TimerIntent` + `TimerPort` | Track-end Arm/Cancel on the engagement’s `TimerPort`; due → `TrackEnded` |
| `boundary::apply_offer` — assign + bags | `PlayerEngagement::engage` binds the store and `apply_domain_player` |
| Domain enums (`LightEffect`, `FileEffect`, …) | `PlayerEffect::Remote` / `PlayerEffect::Timer`. The remote half is the thin command set |

`traffic::policy::step`, `connection_step`, and `file_protocol::policy::step_offer`
are already state in, state out. The music player makes the server-brain story
obvious. The boundary pattern is the same if you wrap another pure step with
load, store, and deliver. Only the player is demoed that way.

---

## Server brain / thin player (teaching only)

```text
┌─────────────────────────────┐         ┌──────────────────────┐
│  Server “brain” (stateless) │         │  Thin player device  │
│  load S → pure step_offer   │  deliver│  Play / Pause        │
│  apply_offer(store, deliver)│ ──────► │  Unpause / Next      │
│  schedule track-end on bag  │         │  (no playlist FSM)   │
│  CC audit/metrics locally   │         └──────────────────────┘
└─────────────────────────────┘
```

- Playlist questions stay on the server. This sample advances with `Next`.
- The device side is the command bag: play, pause, unpause, next.
- The pure step can re-run on any worker that loads the same session value.
- There is no skill SDK, no sockets, and no secrets. The bag records commands.

---

## Engagement recipe (inter-proc)

One **engagement instance** = one session. A multi-session demo constructs
several instances. They may share a `VirtualClock` via `share`.

```text
engage(event):
  previous = store.load().copied().unwrap_or(Idle)
  outcome  = step_offer(previous, event)          // pure
  apply_offer(
    outcome, env, commands,
    apply_domain = |domain, commands| apply_domain_player(domain, commands, timers),
    assign = |next| store.store(*next),
  )
  // assign → CC → domain if Accepted
  // refuse: assign + CC, no domain

fire_due_timeouts():
  // poll_due removes every currently due timer first
  for due in timers.poll_due():
      result = engage(player_event_from_timer_key(due.event_key))
      // DueFireResult { event, result }
      // "fired" means re-engaged
      // result.accepted may be false if state and schedule disagree
```

The store runs on every engage, including a refuse self-successor and the
first contact with an empty store.

`PlayerEngagement::engage` returns `EngagementResult` (`accepted`, `reason`,
`previous`, `next`, `delivered`). `delivered` is the commands appended on an
accept. A refuse returns an empty `delivered` list.

---

## Must / must not (inter-proc extras)

| Must | Must not |
|------|----------|
| Keep the pure step free of the store, delivery, and clocks | Put `load` / `store` inside `step_offer` |
| Deliver domain only on accept (`apply_offer`) | Record thin-player commands on refuse |
| Keep domain list order as deliver order | Reorder Cancel, Arm, and Remote without a reason |
| Call `apply_offer` with store and remote closures | Hand-roll a second assign → CC → domain ladder |
| One session per engagement (N instances for multi-session) | Share one store, command bag, and timer bag across sessions and call them isolated |
| Name the modules so the split is visible (`player` vs `traffic` / `file_protocol`) | Invent a third apply **order** for inter-proc. The bindings differ. The order does not |

---

## See also

- [README](../README.md) — module map and machine kinds
- [authoring-guide.md](authoring-guide.md) — how to add a machine (in-process is the default)
- [timers-and-automatic.md](timers-and-automatic.md) — in-process `TimerPort` recipes
- [glossary.md](glossary.md) — dual-sink, menu, offer
- Source: `src/player/`
- Tests: `#[cfg(test)]` in `src/player/mod.rs` and `src/player/policy.rs`
