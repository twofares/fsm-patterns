# Origins and sources

How this work came about, what it is for, and where its **ideas** come from.
This is provenance for readers. For how the code works today, start at the
[README](../README.md).

---

## What this project is

A **didactic Rust port** of the Kotlin sample at
`~/TwoFares/Workspaces/fsm-patterns`. It shows the same classical
state-machine disciplines as **ordinary application code**:

- no FSM, statechart, or SCXML crate
- the Rust standard library only (`edition = "2021"`; tests use `cargo test`)
- pure step functions that **declare** outcomes; boundaries that **apply** them
- product tables and Mermaid diagrams generated from pure APIs only

It is a **teaching crate**, not a production framework and not a research
reference implementation of any one formal model. Copy a vignette into a
product. Do not wrap this package in a machine trait or a transition registry.

`Cargo.toml` declares `license = "MIT"`.

---

## How the sample came about

The vignettes and the dual-sink rules were worked out in the Kotlin tree.
This crate ports that as-built shape.

| | Kotlin sample | This crate |
|--|--|--|
| **Started** | 2026-07-24 (`Initial snapshot`) | 2026-11-21 (initial port) |
| **Author (git)** | Brian Stiles (`bstiles@bstiles.net`) | Brian Stiles (`bstiles@bstiles.net`) |
| **Location** | `~/TwoFares/Workspaces/fsm-patterns` (was `~/Scratch/fsm`, then briefly `~/TwoFares/Workspaces/fsm`) | `~/TwoFares/Workspaces/fsm-patterns-rust` |
| **Language / build** | Kotlin 2.1.x, Gradle, JDK 17–21 | Rust 2021, Cargo, std only |

### Intent from day one

The first Kotlin README already stated the goal:

> Encode classical FSM, Harel-style hierarchical and orthogonal disciplines,
> and CSP-style process refusal **as ordinary code** — no third-party engine.

Four vignettes shipped in that initial snapshot, and this port keeps all four,
plus the later stateless player:

| Kotlin package | Rust module | Vignette | Discipline taught |
|----------------|-------------|----------|-------------------|
| `flat/` | `traffic` | TrafficLight | Total flat FSM, closed state/event enums, exhaustive `match` |
| `csp/` | `file_protocol` | FileProtocol | Explicit alphabet, per-state menu, refuse non-menu events |
| `gof/` | `connection` | Connection | Hierarchical delegation, enter/exit, Online watchdog |
| `orthogonal/` | `door` | DoorSystem | Concurrent regions (Latch ∥ Swing) and container policy |
| `interproc/` | `player` | PlayerEngagement | Load → pure step → store, thin-player deliver |

### How the Kotlin sample grew (high level)

Evolution is in that repo’s git history. The story, not a commit list:

1. **Core vignettes + shared audit log** — initial snapshot.
2. **Export** — product evaluation of pure steps → Markdown tables + Mermaid.
3. **Effects model** — dual-sink outcomes: shared cross-cutting (audit /
   metric / trace) vs machine-local domain I/O.
4. **Shared boundary helpers** — `applyAccepted`, `applyOffer`,
   `applyFragments`, refuse-only apply, cross-cutting bundles, hierarchy
   planners, recording ports.
5. **Timers and automatic (ε)** — pure `TimerIntent` + boundary `TimerPort` /
   `VirtualClock`; pure `automaticStep` + `drainAutomatic`.
6. **Documentation** — teaching README, authoring guide, timers how-to,
   glossary, origins, optional visual HTML.
7. **Inter-proc / stateless boundary** — load → step → store → remote deliver.
   Contrast: [in-process-vs-interproc.md](in-process-vs-interproc.md).

### What this port changed in the encoding

The disciplines are the same. A few Rust shapes differ from the Kotlin
encoding, and the as-built Rust is what the guides in this crate describe:

| Kotlin | Rust |
|--------|------|
| Packages `flat`, `csp`, `gof`, `orthogonal`, `machine`, `interproc`, `effect`, `export` | Modules `traffic`, `file_protocol`, `connection`, `door`, `player`, `effect`, `boundary`, `hierarchy`, `timer`, `automatic`, `bag`, `export_doc`, `log` |
| Sealed classes | `Copy` enums and exhaustive `match` |
| `RecordingPort` subclass | `RecordingBag<T>` owned by the vignette. No port trait |
| `StatelessPlayerEngagement` | `PlayerEngagement` |
| `AutomaticBoundExceededException` | `Result` and `DrainFailure::Bound` / `Cycle` |
| Live type and pure step in one file | `policy` holds the pure step. The parent holds the live machine and does not re-export the step |
| `ConnectionContext` init runs entry | `Connection::new` does the same. Export calls `connection_step` and does not construct `Connection` |

The port’s own history is short: the initial commit brought the vignettes and
helpers across; a follow-up split each vignette so the pure step cannot see
ports or clocks; a later pass documented how the model types and
`apply_domain_*` functions fit the pattern. These guides are the Rust
counterpart of the Kotlin `docs/` set.

---

## Sources of the *concepts*

None of the following are dependencies. They are the intellectual background
the vignettes echo. The sample implements *disciplines*, not the full tools
from those traditions. Paths below are this crate.

### Classical finite-state machines

**Idea:** a system has a finite set of modes (states); inputs (events) drive
transitions; behavior is “which mode am I in?”

**In this crate:** `traffic` — state and event enums, pure
`policy::step(state, event)`, total engagement (every event handled).

**Background reading (representative):** any standard automata text on
deterministic finite automata and Mealy/Moore machines; UML simple state
machines in the OMG UML Superstructure.

### Harel statecharts (hierarchy and orthogonality)

**Idea (David Harel):** extend FSMs with **depth** (superstates / substates)
and **orthogonality** (concurrent regions) so large mode models stay manageable.

**In this crate:**

- Hierarchy: `connection` — Offline vs Online, with Online containing Idle
  and Transferring; unhandled events bubble; enter/exit planned via
  `plan_transition` and fragments.
- Orthogonality: `door` — Latch and Swing as concurrent regions; container
  guards refuse illegal combinations.

**Not in this crate:** a full statechart interpreter, history connectors,
SCXML semantics, or an industrial tool. Timers and ε edges borrow *names and
motivations* from that world (`after`, completion) without SCXML fidelity.

**Primary concept source:**

- David Harel, “Statecharts: A Visual Formalism for Complex Systems,” *Science
  of Computer Programming*, 1987.

**Related lineage (ideas only):**

- UML state machines (OMG) — hierarchical and concurrent regions.
- W3C **SCXML** — delayed send, cancel, and eventless transitions as a
  feature checklist when timers and ε were added. This crate is not an SCXML
  engine.

### CSP — offer and refusal

**Idea (C. A. R. Hoare and successors):** at each moment a process has an
**acceptance set**. Events outside that set are **refused**.

**In this crate:** `file_protocol` — explicit alphabet; Closed vs Opened
menus; `OfferOutcome::Accepted` or `Refused`; a refuse cannot declare domain
I/O. `handoff` — alphabetised parallel of two participants; a shared event
is taken only when both offer it. `dispatch` — hiding the synchronizing
choice, so both visible continuations stay in the pure result.

**Not in this crate:** a CSP model checker, an arbitrary-sized process
network, renaming, or divergence checking.

**Primary concept source:**

- C. A. R. Hoare, *Communicating Sequential Processes*. The failures/refusals
  literature (Brookes, Hoare, Roscoe) is the formal background for “refusal.”

### GoF State pattern

**Idea (*Design Patterns*, Gamma et al.):** state-specific behavior is
selected by the current mode; a transition replaces that mode.

**In this crate:** `connection::policy` — `on_event` on a node, parent
delegation via `dispatch_with_delegation`, and the live `Connection` replaces
the leaf after fragments apply. The module name is `connection`. The Kotlin
package was `gof/` to mark the State-pattern angle. The vignette also teaches
superstate delegation, which a flat State demo does not.

**Primary concept source:**

- Erich Gamma, Richard Helm, Ralph Johnson, John Vlissides, *Design Patterns:
  Elements of Reusable Object-Oriented Software* (Addison-Wesley, 1994) —
  **State**.

### Dual-sink effects, pure declare / boundary apply

**Idea:** separate “what the transition means for the business” from “what we
log, metric, and trace,” and keep the step free of I/O so tables and tests
stay pure. This is **sample-local architecture**, not one paper.

**Lineage:** effects → cross-cutting families → shared `apply_*` helpers →
domain apply that fans one list out to a bag and a `TimerPort`. The point is
that a person or an agent can copy a recipe without inventing a mini engine.

### Timers and automatic (ε) transitions

**Idea:** delayed events and eventless completion show up as SCXML delayed
send, UML `after(t)`, and statechart completion. This sample encodes them as
domain `TimerIntent` + `TimerPort`, and `automatic_step` + `drain_automatic`,
still dual-sink.

**Concept sources:** SCXML delayed send / cancel; UML time events; statechart
eventless transitions. The **implementation** belongs to this sample’s
dual-sink model (see [timers-and-automatic.md](timers-and-automatic.md)).

---

## Sources of the *code* (and vignette stories)

| Question | Answer |
|----------|--------|
| Fork of an open-source FSM library? | **No.** The crate has no FSM dependency. |
| Generated from SCXML or UML models? | **No.** Hand-written vignettes and shared helpers, ported from the Kotlin sample. |
| Port of some other public sample? | **No known upstream** beyond `../fsm-patterns`. The shapes are common teaching examples, written for that sample and then ported. |
| Who owns the code? | Authored in this workspace. The Kotlin tree began under Scratch. Treat both as the project’s own sample. This crate’s manifest says MIT. |

### Why these vignette stories?

They are **stock teaching domains**:

| Vignette | Why it’s familiar |
|----------|-------------------|
| **Traffic light** | Classic total FSM (modes, timed advance, emergency). |
| **File open/read/close** | A tiny session **protocol** with a clear **menu** — a good shape for CSP-style refuse. |
| **Network connection** | A hierarchical session (offline / online idle / transferring), plus a watchdog. |
| **Door latch ∥ swing** | Two independent concerns that must both be right, plus a policy guard. |
| **Thin music player** | A stateless brain and a small remote command set, so load/store/deliver is obvious. |

Domain ops (drive lamp, open handle, open session, actuators, play/pause) are
**recording bags** for demos and tests.

### Shared kernel vs vignettes

| Layer | Role | Origin |
|-------|------|--------|
| `traffic`, `file_protocol`, `connection`, `door`, `player` | Story + machine-local types | Teaching vignettes, ported |
| `effect`, `boundary`, `hierarchy`, `timer`, `automatic`, `bag`, `export_doc`, `log` | Outcomes, apply, timers, tables | The shared kernel of the Kotlin sample, ported |
| `docs/` | Teaching and as-built how-tos | Adapted from the Kotlin `docs/` to these module and type names |

---

## What this document is *not*

- A survey of FSMs, CSP, or statecharts
- A claim of formal equivalence to Harel, SCXML, or CSP semantics
- A changelog (use `git log` in this crate and in `../fsm-patterns`)
- An authoring checklist (use [authoring-guide.md](authoring-guide.md))

If a concept in the code disagrees with a classical definition, **the as-built
Rust and these guides win** for this crate. The classical sources explain why
the vignette exists.

---

## See also

- [README](../README.md) — how the crate works now
- [glossary.md](glossary.md) — terms (FSM, CSP, GoF, statechart)
- [authoring-guide.md](authoring-guide.md) — extend a machine
- [timers-and-automatic.md](timers-and-automatic.md) — delayed and ε edges
- [in-process-vs-interproc.md](in-process-vs-interproc.md) — the two boundary styles
- The Kotlin originals in `../fsm-patterns/docs/`
