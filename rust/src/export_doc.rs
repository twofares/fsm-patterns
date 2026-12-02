//! Machine: flat (total), CSP / partial, hierarchical, orthogonal, automatic (ε).
//!
//! Product export. Pure steps only: no live connection, no clock advance, no timer poll.
//! PlayerControl has no product table.

use crate::connection::policy::{connection_step, ConnEvent, ConnState, ConnectionEffect};
use crate::door::policy::{
    latch_step, swing_step, LatchEffect, LatchEvent, LatchState, SwingEffect, SwingEvent,
    SwingState,
};
use crate::effect::{OfferOutcome, StepResult};
use crate::file_protocol::policy::{
    step_offer as file_step_offer, FileEffect, FileEvent, FileState,
};
use crate::hierarchy::HierarchyStep;
use crate::traffic::policy::{
    automatic_step, step as light_step, LightEffect, LightEvent, LightState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    Accepted,
    Refused,
}

impl TransitionKind {
    pub fn label(self) -> &'static str {
        match self {
            TransitionKind::Accepted => "ACCEPTED",
            TransitionKind::Refused => "REFUSED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRow {
    pub from: String,
    pub event: String,
    pub to: String,
    pub kind: TransitionKind,
    pub effects: Vec<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionTable {
    pub machine: String,
    pub rows: Vec<TransitionRow>,
}

impl TransitionTable {
    pub fn accepted(&self) -> impl Iterator<Item = &TransitionRow> {
        self.rows
            .iter()
            .filter(|row| row.kind == TransitionKind::Accepted)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateNode {
    pub name: String,
    pub children: Vec<StateNode>,
}

pub struct MachineExport {
    pub machine: String,
    pub table: TransitionTable,
    pub mermaid: String,
    pub extra_tables: Vec<TransitionTable>,
}

fn push_line(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

pub fn product_evaluate_total<S, E, D>(
    machine: &str,
    states: &[S],
    events: &[E],
    state_label: impl Fn(&S) -> String,
    event_label: impl Fn(&E) -> String,
    step: impl Fn(&S, &E) -> StepResult<S, D>,
    domain_label: impl Fn(&D) -> String,
) -> TransitionTable {
    let mut rows = Vec::new();
    for state in states {
        for event in events {
            let result = step(state, event);
            rows.push(TransitionRow {
                from: state_label(state),
                event: event_label(event),
                to: state_label(&result.next),
                kind: TransitionKind::Accepted,
                effects: result.export_labels(&domain_label),
                note: None,
            });
        }
    }
    TransitionTable {
        machine: machine.to_string(),
        rows,
    }
}

pub struct ProductOffer<'a, S, E> {
    pub machine: &'a str,
    pub states: &'a [S],
    pub events: &'a [E],
    pub refusal_note: &'a str,
}

pub fn product_evaluate_offer<S, E, D>(
    offer: ProductOffer<'_, S, E>,
    state_label: impl Fn(&S) -> String,
    event_label: impl Fn(&E) -> String,
    step_offer: impl Fn(&S, &E) -> OfferOutcome<S, D>,
    domain_label: impl Fn(&D) -> String,
) -> TransitionTable {
    let ProductOffer {
        machine,
        states,
        events,
        refusal_note,
    } = offer;
    let mut rows = Vec::new();
    for state in states {
        for event in events {
            let outcome = step_offer(state, event);
            let kind = if outcome.is_accepted() {
                TransitionKind::Accepted
            } else {
                TransitionKind::Refused
            };
            let note = if outcome.is_accepted() {
                None
            } else {
                Some(refusal_note.to_string())
            };
            rows.push(TransitionRow {
                from: state_label(state),
                event: event_label(event),
                to: state_label(outcome.next()),
                kind,
                effects: outcome.export_labels(&domain_label),
                note,
            });
        }
    }
    TransitionTable {
        machine: machine.to_string(),
        rows,
    }
}

pub struct ProductHierarchy<'a, S, E> {
    pub machine: &'a str,
    pub leaves: &'a [S],
    pub events: &'a [E],
    pub refusal_note: &'a str,
}

pub fn product_evaluate_hierarchy<S, E, D>(
    hierarchy: ProductHierarchy<'_, S, E>,
    state_label: impl Fn(&S) -> String,
    event_label: impl Fn(&E) -> String,
    step: impl Fn(&S, &E) -> HierarchyStep<S, D>,
    domain_label: impl Fn(&D) -> String,
) -> TransitionTable {
    let ProductHierarchy {
        machine,
        leaves,
        events,
        refusal_note,
    } = hierarchy;
    let mut rows = Vec::new();
    for leaf in leaves {
        for event in events {
            match step(leaf, event) {
                HierarchyStep::Unhandled { effects } => rows.push(TransitionRow {
                    from: state_label(leaf),
                    event: event_label(event),
                    to: state_label(leaf),
                    kind: TransitionKind::Refused,
                    effects: effects.export_labels(&domain_label),
                    note: Some(refusal_note.to_string()),
                }),
                HierarchyStep::Handled { next, effects } => rows.push(TransitionRow {
                    from: state_label(leaf),
                    event: event_label(event),
                    to: state_label(&next),
                    kind: TransitionKind::Accepted,
                    effects: effects.export_labels(&domain_label),
                    note: None,
                }),
            }
        }
    }
    TransitionTable {
        machine: machine.to_string(),
        rows,
    }
}

pub fn product_evaluate_automatic<S, D>(
    states: &[S],
    state_label: impl Fn(&S) -> String,
    automatic: impl Fn(&S) -> Option<StepResult<S, D>>,
    domain_label: impl Fn(&D) -> String,
) -> Vec<TransitionRow> {
    let mut rows = Vec::new();
    for state in states {
        if let Some(result) = automatic(state) {
            rows.push(TransitionRow {
                from: state_label(state),
                event: "ε".to_string(),
                to: state_label(&result.next),
                kind: TransitionKind::Accepted,
                effects: result.export_labels(&domain_label),
                note: Some("eventless".to_string()),
            });
        }
    }
    rows
}

pub fn evaluate_traffic_light() -> TransitionTable {
    let states = [
        LightState::Red,
        LightState::Green,
        LightState::Yellow,
        LightState::Flash,
    ];
    let events = [
        LightEvent::Tick,
        LightEvent::Emergency,
        LightEvent::DwellElapsed,
    ];
    let mut total = product_evaluate_total(
        "TrafficLight",
        &states,
        &events,
        |s| s.label().to_string(),
        |e| e.label().to_string(),
        |s, e| light_step(*s, *e),
        LightEffect::export_label,
    );
    total.rows.extend(product_evaluate_automatic(
        &states,
        |s| s.label().to_string(),
        |s| automatic_step(*s),
        LightEffect::export_label,
    ));
    total
}

pub fn evaluate_file_protocol() -> TransitionTable {
    product_evaluate_offer(
        ProductOffer {
            machine: "FileProtocol",
            states: &[FileState::Closed, FileState::Opened],
            events: &[FileEvent::Open, FileEvent::Read, FileEvent::Close],
            refusal_note: "not in menu",
        },
        |s| s.label().to_string(),
        |e| e.label().to_string(),
        |s, e| file_step_offer(*s, *e),
        FileEffect::export_label,
    )
}

pub fn evaluate_connection() -> TransitionTable {
    product_evaluate_hierarchy(
        ProductHierarchy {
            machine: "Connection",
            leaves: &[ConnState::Offline, ConnState::Idle, ConnState::Transferring],
            events: &[
                ConnEvent::Connect,
                ConnEvent::Disconnect,
                ConnEvent::StartTransfer,
                ConnEvent::FinishTransfer,
                ConnEvent::Heartbeat,
                ConnEvent::WatchdogTimeout,
            ],
            refusal_note: "no state in hierarchy accepted event",
        },
        |s| s.name().to_string(),
        |e| e.label().to_string(),
        |s, e| connection_step(*s, *e),
        ConnectionEffect::export_label,
    )
}

pub fn evaluate_latch() -> TransitionTable {
    product_evaluate_total(
        "Latch",
        &[LatchState::Locked, LatchState::Unlocked],
        &[LatchEvent::Lock, LatchEvent::Unlock],
        |s| s.label().to_string(),
        |e| e.label().to_string(),
        |s, e| latch_step(*s, *e),
        LatchEffect::export_label,
    )
}

pub fn evaluate_swing() -> TransitionTable {
    product_evaluate_total(
        "Swing",
        &[SwingState::Closed, SwingState::Open],
        &[SwingEvent::OpenDoor, SwingEvent::CloseDoor],
        |s| s.label().to_string(),
        |e| e.label().to_string(),
        |s, e| swing_step(*s, *e),
        SwingEffect::export_label,
    )
}

fn remember(states: &mut Vec<String>, name: &str) {
    if !states.iter().any(|s| s == name) {
        states.push(name.to_string());
    }
}

pub fn format_markdown_table(table: &TransitionTable) -> String {
    let mut out = String::new();
    push_line(&mut out, &format!("### {} transition table", table.machine));
    push_line(&mut out, "");
    push_line(&mut out, "| From | Event | To | Kind | Effects | Note |");
    push_line(&mut out, "| --- | --- | --- | --- | --- | --- |");
    for row in &table.rows {
        let note = row.note.as_deref().unwrap_or("");
        let effects = row.effects.join(", ");
        push_line(
            &mut out,
            &format!(
                "| {} | {} | {} | {} | {effects} | {note} |",
                row.from,
                row.event,
                row.to,
                row.kind.label()
            ),
        );
    }
    out.trim_end().to_string()
}

pub fn format_mermaid_flat(table: &TransitionTable, diagram_title: &str) -> String {
    let mut out = String::new();
    push_line(&mut out, "stateDiagram-v2");
    push_line(
        &mut out,
        &format!("  %% {diagram_title} (flat product edges)"),
    );
    let mut states = Vec::new();
    for row in table.accepted() {
        remember(&mut states, &row.from);
        remember(&mut states, &row.to);
    }
    for state in &states {
        push_line(&mut out, &format!("  {state}"));
    }
    for row in table.accepted() {
        push_line(
            &mut out,
            &format!("  {} --> {} : {}", row.from, row.to, row.event),
        );
    }
    out.trim_end().to_string()
}

fn emit_state(out: &mut String, node: &StateNode, indent: usize) {
    let pad = "  ".repeat(indent);
    if node.children.is_empty() {
        push_line(out, &format!("{pad}{}", node.name));
    } else {
        push_line(out, &format!("{pad}state {} {{", node.name));
        for child in &node.children {
            emit_state(out, child, indent + 1);
        }
        push_line(out, &format!("{pad}}}"));
    }
}

pub fn format_mermaid_hierarchical(
    machine: &str,
    tree: &StateNode,
    table: &TransitionTable,
) -> String {
    let mut out = String::new();
    push_line(&mut out, "stateDiagram-v2");
    push_line(
        &mut out,
        &format!("  %% {machine} (hierarchical composites + product edges)"),
    );
    for child in &tree.children {
        emit_state(&mut out, child, 1);
    }
    for row in table.accepted() {
        push_line(
            &mut out,
            &format!("  {} --> {} : {}", row.from, row.to, row.event),
        );
    }
    push_line(&mut out, "  %% composites: Online");
    out.trim_end().to_string()
}

pub fn format_mermaid_door(latch: &TransitionTable, swing: &TransitionTable) -> String {
    let mut out = String::new();
    push_line(&mut out, "stateDiagram-v2");
    push_line(&mut out, "  %% DoorSystem (orthogonal concurrent regions)");
    push_line(&mut out, "  state DoorSystem {");
    for (index, (name, table)) in [("Latch", latch), ("Swing", swing)].iter().enumerate() {
        if index > 0 {
            push_line(&mut out, "    --");
        }
        push_line(&mut out, &format!("    state {name} {{"));
        let mut states = Vec::new();
        for row in table.accepted() {
            remember(&mut states, &row.from);
            remember(&mut states, &row.to);
        }
        for state in &states {
            push_line(&mut out, &format!("      {state}"));
        }
        for row in table.accepted() {
            push_line(
                &mut out,
                &format!("      {} --> {} : {}", row.from, row.to, row.event),
            );
        }
        push_line(&mut out, "    }");
    }
    push_line(&mut out, "  }");
    push_line(&mut out, "  note right of DoorSystem");
    push_line(
        &mut out,
        "    Container guards (not product states): Open only if Unlocked; Lock only if Closed",
    );
    push_line(&mut out, "  end note");
    out.trim_end().to_string()
}

fn with_region(table: &TransitionTable, region: &str) -> Vec<TransitionRow> {
    table
        .rows
        .iter()
        .map(|row| {
            let mut copy = row.clone();
            if copy.note.is_none() {
                copy.note = Some(format!("region={region}"));
            }
            copy
        })
        .collect()
}

pub fn export_traffic_light() -> MachineExport {
    let table = evaluate_traffic_light();
    let mermaid = format_mermaid_flat(&table, "TrafficLight");
    MachineExport {
        machine: table.machine.clone(),
        table,
        mermaid,
        extra_tables: Vec::new(),
    }
}

pub fn export_file_protocol() -> MachineExport {
    let table = evaluate_file_protocol();
    let mermaid = format_mermaid_flat(&table, "FileProtocol (accepted edges; refusals in table)");
    MachineExport {
        machine: table.machine.clone(),
        table,
        mermaid,
        extra_tables: Vec::new(),
    }
}

pub fn export_connection() -> MachineExport {
    let table = evaluate_connection();
    let tree = StateNode {
        name: "ConnectionRoot".into(),
        children: vec![
            StateNode {
                name: "Offline".into(),
                children: Vec::new(),
            },
            StateNode {
                name: "Online".into(),
                children: vec![
                    StateNode {
                        name: "Idle".into(),
                        children: Vec::new(),
                    },
                    StateNode {
                        name: "Transferring".into(),
                        children: Vec::new(),
                    },
                ],
            },
        ],
    };
    let mermaid = format_mermaid_hierarchical("Connection", &tree, &table);
    MachineExport {
        machine: table.machine.clone(),
        table,
        mermaid,
        extra_tables: Vec::new(),
    }
}

pub fn export_door_system() -> MachineExport {
    let latch = evaluate_latch();
    let swing = evaluate_swing();
    let mermaid = format_mermaid_door(&latch, &swing);
    let combined = TransitionTable {
        machine: "DoorSystem".into(),
        rows: {
            let mut rows = with_region(&latch, "Latch");
            rows.extend(with_region(&swing, "Swing"));
            rows
        },
    };
    MachineExport {
        machine: "DoorSystem".into(),
        table: combined,
        mermaid,
        extra_tables: vec![latch, swing],
    }
}

/// Deterministic Markdown document. Header may name Rust. Table rows and Mermaid match the sample.
pub fn export_all_document() -> String {
    let parts = [
        export_traffic_light(),
        export_file_protocol(),
        export_connection(),
        export_door_system(),
    ];
    let table_count: usize = parts.iter().map(|p| 1 + p.extra_tables.len()).sum();
    let mut out = String::new();
    push_line(
        &mut out,
        "# Generated state transition tables and Mermaid diagrams",
    );
    push_line(&mut out, "");
    push_line(
        &mut out,
        "Product evaluation of shipped pure APIs + structure-preserving hierarchy/orthogonality.",
    );
    push_line(
        &mut out,
        "Tables include declared effects from pure steps (not interpreter side effects).",
    );
    push_line(&mut out, "Stdlib only — no FSM/statechart engines.");
    push_line(
        &mut out,
        "Rust port of fsm-patterns: ordinary functions, no FSM crate.",
    );
    push_line(&mut out, "");
    let names: Vec<&str> = parts.iter().map(|p| p.machine.as_str()).collect();
    for part in &parts {
        push_line(&mut out, &format!("## {}", part.machine));
        push_line(&mut out, "");
        push_line(&mut out, &format_markdown_table(&part.table));
        push_line(&mut out, "");
        for extra in &part.extra_tables {
            push_line(&mut out, &format_markdown_table(extra));
            push_line(&mut out, "");
        }
        push_line(&mut out, "```mermaid");
        push_line(&mut out, &part.mermaid);
        push_line(&mut out, "```");
        push_line(&mut out, "");
    }
    push_line(
        &mut out,
        &format!(
            "<!-- machines: {} tables={table_count} -->",
            names.join(", ")
        ),
    );
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::Path;

    fn data_rows(doc: &str) -> Vec<String> {
        doc.lines()
            .filter(|line| {
                let line = line.trim();
                line.starts_with('|') && !line.contains("| From |") && !line.contains("| --- |")
            })
            .map(|line| line.trim().to_string())
            .collect()
    }

    fn mermaid_blocks(doc: &str) -> Vec<String> {
        let mut blocks = Vec::new();
        let mut current = None;
        for line in doc.lines() {
            if line.trim() == "```mermaid" {
                current = Some(String::new());
            } else if line.trim() == "```" {
                if let Some(block) = current.take() {
                    blocks.push(block.trim_end().to_string());
                }
            } else if let Some(block) = current.as_mut() {
                block.push_str(line);
                block.push('\n');
            }
        }
        blocks
    }

    fn oracle() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fsm-patterns/export.md");
        std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
    }

    #[test]
    pub(crate) fn export_rows_match_the_kotlin_oracle() {
        let doc = export_all_document();
        let again = export_all_document();
        assert_eq!(doc, again, "two pure exports are byte-identical");
        assert!(!doc.contains("PlayerControl"));
        assert!(doc.contains("stateDiagram-v2"));
        assert!(doc.contains("state Online"));
        assert!(doc.contains("\n    --\n"));
        let rust_rows = data_rows(&doc);
        let oracle_rows = data_rows(&oracle());
        assert_eq!(rust_rows.len(), oracle_rows.len());
        for (index, (rust_row, oracle_row)) in rust_rows.iter().zip(oracle_rows.iter()).enumerate()
        {
            assert_eq!(rust_row, oracle_row, "row {index}");
        }
        assert_eq!(mermaid_blocks(&doc), mermaid_blocks(&oracle()));
    }

    #[test]
    pub(crate) fn committed_export_matches_the_function() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("export.md");
        let committed = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
        assert_eq!(committed, export_all_document());
    }
}
