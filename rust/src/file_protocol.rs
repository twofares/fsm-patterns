//! File session: partial machine. Closed offers Open. Opened offers Read and Close.
//! Anything else stays put, records refusal observability, and records no file operation.
//! `OfferOutcome::Refused` has no domain field. `apply_offer` runs domain only on accept.

use crate::bag::RecordingBag;
use crate::boundary::apply_offer;
use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, CrossCuttingEnv,
    OfferOutcome,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOp {
    Open,
    Read,
    Close,
}

impl FileOp {
    pub fn label(self) -> &'static str {
        match self {
            FileOp::Open => "Open",
            FileOp::Read => "Read",
            FileOp::Close => "Close",
        }
    }
}

pub fn menu(state: FileState) -> &'static [FileEvent] {
    match state {
        FileState::Closed => &[FileEvent::Open],
        FileState::Opened => &[FileEvent::Read, FileEvent::Close],
    }
}

fn menu_text(events: &[FileEvent]) -> String {
    let labels: Vec<&str> = events.iter().map(|e| e.label()).collect();
    format!("[{}]", labels.join(", "))
}

pub fn pure_when_accepted(state: FileState, event: FileEvent) -> FileState {
    match (state, event) {
        (FileState::Closed, FileEvent::Open) => FileState::Opened,
        (FileState::Opened, FileEvent::Read) => FileState::Opened,
        (FileState::Opened, FileEvent::Close) => FileState::Closed,
        _ => panic!("pure_when_accepted called outside menu: {state:?} + {event:?}"),
    }
}

pub fn step_offer(state: FileState, event: FileEvent) -> OfferOutcome<FileState, FileEffect> {
    let offered = menu(state);
    if !offered.contains(&event) {
        let reason = format!("event not in current menu {}; refused", menu_text(offered));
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
    }
    let next = pure_when_accepted(state, event);
    let domain = match event {
        FileEvent::Open => FileEffect::OpenHandle,
        FileEvent::Read => FileEffect::ReadChunk,
        FileEvent::Close => FileEffect::CloseHandle,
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
        domain: vec![domain],
    }
}

pub fn apply_domain_file(domain: &[FileEffect], port: &mut RecordingBag<FileOp>) {
    for effect in domain {
        let op = match effect {
            FileEffect::OpenHandle => FileOp::Open,
            FileEffect::ReadChunk => FileOp::Read,
            FileEffect::CloseHandle => FileOp::Close,
        };
        port.record(op);
    }
}

pub struct FileProtocol {
    pub state: FileState,
    pub cross_cutting: CrossCuttingEnv,
    pub ops: RecordingBag<FileOp>,
}

impl FileProtocol {
    pub fn new() -> Self {
        Self {
            state: FileState::Closed,
            cross_cutting: CrossCuttingEnv::new(),
            ops: RecordingBag::new(),
        }
    }

    pub fn offer(&mut self, event: FileEvent) -> bool {
        let result = step_offer(self.state, event);
        let accepted = result.is_accepted();
        let FileProtocol {
            state,
            cross_cutting,
            ops,
        } = self;
        apply_offer(&result, cross_cutting, ops, apply_domain_file, |next| {
            *state = *next
        });
        accepted
    }
}

impl Default for FileProtocol {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_while_closed_records_no_file_op_and_open_read_close_ends_closed() {
        let refused = step_offer(FileState::Closed, FileEvent::Read);
        assert!(matches!(refused, OfferOutcome::Refused { .. }));
        let labels = refused.export_labels(FileEffect::export_label);
        assert!(labels.iter().any(|l| l == "Audit.LogRefusal"));
        assert!(!labels
            .iter()
            .any(|l| l.contains("Handle") || l.contains("Chunk")));

        let mut file = FileProtocol::new();
        assert!(!file.offer(FileEvent::Read));
        assert!(file.ops.is_empty());
        assert_eq!(file.state, FileState::Closed);
        assert_eq!(file.cross_cutting.metrics.get("csp.refuse"), 1);

        assert!(file.offer(FileEvent::Open));
        assert!(file.offer(FileEvent::Read));
        assert!(file.offer(FileEvent::Close));
        assert_eq!(file.state, FileState::Closed);
        assert_eq!(
            file.ops.items(),
            &[FileOp::Open, FileOp::Read, FileOp::Close]
        );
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
