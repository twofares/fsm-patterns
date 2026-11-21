//! Machine: CSP / partial.
//!
//! Live file session. `offer` runs the pure step, then `apply_offer`.
//! Domain runs only on accept, so a refusal records no file operation.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::apply_offer;
use crate::effect::CrossCuttingEnv;

use policy::{step_offer, FileEffect, FileEvent, FileState};

/// The recorded write delivered on accept.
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

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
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

/// Owns the current mode, `CrossCuttingEnv`, and the ports; the transition match stays in `policy`.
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

    /// Runs `step_offer`, then `apply_offer`. Domain runs only on accept,
    /// so a refusal records no file operation.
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
}
