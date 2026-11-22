//! Machine: CSP / partial.
//!
//! File session: partial machine. Closed offers Open. Opened offers Read and Close.
//! Anything else stays put and declares refusal observability. No file operation is named.
//! `OfferOutcome::Refused` has no domain field.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, OfferOutcome,
};

/// Closed set of modes the step matches on; `label` is for logs and tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileState {
    Closed,
    Opened,
}

impl FileState {
    pub fn label(self) -> &'static str {
        match self {
            FileState::Closed => "Closed",
            FileState::Opened => "Opened",
        }
    }
}

/// Closed alphabet for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEvent {
    Open,
    Read,
    Close,
}

impl FileEvent {
    pub fn label(self) -> &'static str {
        match self {
            FileEvent::Open => "Open",
            FileEvent::Read => "Read",
            FileEvent::Close => "Close",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileEffect {
    OpenHandle,
    ReadChunk,
    CloseHandle,
}

impl FileEffect {
    pub fn export_label(&self) -> String {
        match self {
            FileEffect::OpenHandle => "OpenHandle".to_string(),
            FileEffect::ReadChunk => "ReadChunk".to_string(),
            FileEffect::CloseHandle => "CloseHandle".to_string(),
        }
    }
}

fn accepted(state: FileState, event: FileEvent) -> Option<(FileState, Vec<FileEffect>)> {
    match (state, event) {
        (FileState::Closed, FileEvent::Open) => {
            Some((FileState::Opened, vec![FileEffect::OpenHandle]))
        }
        (FileState::Opened, FileEvent::Read) => {
            Some((FileState::Opened, vec![FileEffect::ReadChunk]))
        }
        (FileState::Opened, FileEvent::Close) => {
            Some((FileState::Closed, vec![FileEffect::CloseHandle]))
        }
        (FileState::Closed, FileEvent::Read | FileEvent::Close) => None,
        (FileState::Opened, FileEvent::Open) => None,
    }
}

pub fn menu(state: FileState) -> Vec<FileEvent> {
    [FileEvent::Open, FileEvent::Read, FileEvent::Close]
        .into_iter()
        .filter(|event| accepted(state, *event).is_some())
        .collect()
}

fn menu_text(events: &[FileEvent]) -> String {
    let labels: Vec<&str> = events.iter().map(|e| e.label()).collect();
    format!("[{}]", labels.join(", "))
}

/// Accept carries domain. `OfferOutcome::Refused` has no domain field,
/// so a decline cannot name I/O. `FileProtocol::offer` applies the result.
pub fn step_offer(state: FileState, event: FileEvent) -> OfferOutcome<FileState, FileEffect> {
    let Some((next, domain)) = accepted(state, event) else {
        let offered = menu(state);
        let reason = format!("event not in current menu {}; refused", menu_text(&offered));
        return OfferOutcome::Refused {
            cross_cutting: refuse_cross_cutting(
                "FileProtocol",
                state.label(),
                event.label(),
                &reason,
                "csp.refuse",
                "csp.refuse",
                &reason,
            ),
            reason,
            next: state,
        };
    };
    OfferOutcome::Accepted {
        next,
        cross_cutting: accept_transition_cross_cutting(
            "FileProtocol",
            state.label(),
            event.label(),
            next.label(),
            vec![metric_inc("csp.accept")],
        ),
        domain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_while_closed_declares_refusal_and_no_domain() {
        let refused = step_offer(FileState::Closed, FileEvent::Read);
        assert!(matches!(refused, OfferOutcome::Refused { .. }));
        let labels = refused.export_labels(FileEffect::export_label);
        assert!(labels.iter().any(|l| l == "Audit.LogRefusal"));
        assert!(!labels
            .iter()
            .any(|l| l.contains("Handle") || l.contains("Chunk")));
    }

    #[test]
    fn opened_refuses_a_second_open_with_menu_text() {
        let refused = step_offer(FileState::Opened, FileEvent::Open);
        match refused {
            OfferOutcome::Refused { reason, next, .. } => {
                assert_eq!(next, FileState::Opened);
                assert_eq!(reason, "event not in current menu [Read, Close]; refused");
            }
            OfferOutcome::Accepted { .. } => panic!("open while opened must refuse"),
        }
    }
}
