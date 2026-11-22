//! Machine: alphabetised parallel composition.
//!
//! Live handoff of a sender and a receiver. `offer` applies `handoff_step`.
//! A refusal assigns neither participant and performs no domain I/O.
//! Accepted domain runs sender intents, then receiver intents.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::apply_refusal;
use crate::effect::{apply_cross_cutting, CrossCuttingEnv};

use policy::{
    handoff_step, HandoffEffect, HandoffEvent, HandoffStep, Participation, ReceiverState,
    SenderState, INITIAL_RECEIVER, INITIAL_SENDER,
};

/// The recorded write delivered on accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffOp {
    Stage,
    Send,
    Receive,
    Store,
}

impl HandoffOp {
    pub fn label(self) -> &'static str {
        match self {
            HandoffOp::Stage => "Stage",
            HandoffOp::Send => "Send",
            HandoffOp::Receive => "Receive",
            HandoffOp::Store => "Store",
        }
    }
}

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_handoff(domain: &[HandoffEffect], port: &mut RecordingBag<HandoffOp>) {
    for effect in domain {
        let op = match effect {
            HandoffEffect::Stage => HandoffOp::Stage,
            HandoffEffect::Send => HandoffOp::Send,
            HandoffEffect::Receive => HandoffOp::Receive,
            HandoffEffect::Store => HandoffOp::Store,
        };
        port.record(op);
    }
}

/// Owns both participants, `CrossCuttingEnv`, and the port. The parallel match stays in `policy`.
pub struct Handoff {
    pub sender: SenderState,
    pub receiver: ReceiverState,
    pub cross_cutting: CrossCuttingEnv,
    pub ops: RecordingBag<HandoffOp>,
}

impl Handoff {
    pub fn new() -> Self {
        Self {
            sender: INITIAL_SENDER,
            receiver: INITIAL_RECEIVER,
            cross_cutting: CrossCuttingEnv::new(),
            ops: RecordingBag::new(),
        }
    }

    /// Runs `handoff_step`, then assigns only participants that took the event.
    /// Domain runs only on accept, sender effects before receiver effects.
    pub fn offer(&mut self, event: HandoffEvent) -> bool {
        let result = handoff_step(self.sender, self.receiver, event);
        match result {
            HandoffStep::Accepted {
                participation,
                sender,
                receiver,
                cross_cutting,
                domain,
            } => {
                apply_cross_cutting(&cross_cutting, &mut self.cross_cutting);
                match participation {
                    Participation::Shared => {
                        self.sender = sender;
                        self.receiver = receiver;
                    }
                    Participation::SenderOnly => self.sender = sender,
                    Participation::ReceiverOnly => self.receiver = receiver,
                }
                apply_domain_handoff(&domain, &mut self.ops);
                true
            }
            HandoffStep::Refused {
                cross_cutting,
                sender: _,
                receiver: _,
                reason: _,
            } => {
                apply_refusal(&cross_cutting, &mut self.cross_cutting);
                false
            }
        }
    }
}

impl Default for Handoff {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_refuse_from_idle_records_no_domain() {
        let pure = handoff_step(INITIAL_SENDER, INITIAL_RECEIVER, HandoffEvent::Transfer);
        match pure {
            HandoffStep::Refused {
                sender,
                receiver,
                reason,
                cross_cutting: _,
            } => {
                assert_eq!(sender, SenderState::Idle);
                assert_eq!(receiver, ReceiverState::Empty);
                assert!(reason.contains("sender does not offer it"));
            }
            HandoffStep::Accepted { .. } => panic!("transfer while idle must refuse"),
        }

        let mut handoff = Handoff::new();
        assert!(!handoff.offer(HandoffEvent::Transfer));
        assert_eq!(handoff.sender, SenderState::Idle);
        assert_eq!(handoff.receiver, ReceiverState::Empty);
        assert!(handoff.ops.is_empty());
        assert_eq!(handoff.cross_cutting.metrics.get("handoff.refuse"), 1);
        assert_eq!(handoff.cross_cutting.metrics.get("handoff.accept"), 0);
    }

    #[test]
    fn private_load_advances_only_the_sender() {
        let pure = handoff_step(INITIAL_SENDER, INITIAL_RECEIVER, HandoffEvent::Load);
        match pure {
            HandoffStep::Accepted {
                participation,
                sender,
                receiver,
                domain,
                ..
            } => {
                assert_eq!(participation, Participation::SenderOnly);
                assert_eq!(sender, SenderState::Holding);
                assert_eq!(receiver, ReceiverState::Empty);
                assert_eq!(domain, vec![HandoffEffect::Stage]);
            }
            HandoffStep::Refused { .. } => panic!("load while idle must accept"),
        }

        let mut handoff = Handoff::new();
        assert!(handoff.offer(HandoffEvent::Load));
        assert_eq!(handoff.sender, SenderState::Holding);
        assert_eq!(handoff.receiver, ReceiverState::Empty);
        assert_eq!(handoff.ops.items(), &[HandoffOp::Stage]);
    }

    #[test]
    fn shared_accept_advances_both_and_records_both_domain_effects() {
        let mut handoff = Handoff::new();
        assert!(handoff.offer(HandoffEvent::Load));
        let pure = handoff_step(handoff.sender, handoff.receiver, HandoffEvent::Transfer);
        match pure {
            HandoffStep::Accepted {
                participation,
                sender,
                receiver,
                domain,
                ..
            } => {
                assert_eq!(participation, Participation::Shared);
                assert_eq!(sender, SenderState::Idle);
                assert_eq!(receiver, ReceiverState::Full);
                assert_eq!(domain, vec![HandoffEffect::Send, HandoffEffect::Receive]);
            }
            HandoffStep::Refused { .. } => panic!("transfer while holding and empty must accept"),
        }

        assert!(handoff.offer(HandoffEvent::Transfer));
        assert_eq!(handoff.sender, SenderState::Idle);
        assert_eq!(handoff.receiver, ReceiverState::Full);
        assert_eq!(
            handoff.ops.items(),
            &[HandoffOp::Stage, HandoffOp::Send, HandoffOp::Receive]
        );
    }

    #[test]
    fn receiver_refusal_of_transfer_leaves_both_states_and_adds_no_domain() {
        let mut handoff = Handoff::new();
        assert!(handoff.offer(HandoffEvent::Load));
        assert!(handoff.offer(HandoffEvent::Transfer));
        assert!(handoff.offer(HandoffEvent::Load));
        assert_eq!(handoff.sender, SenderState::Holding);
        assert_eq!(handoff.receiver, ReceiverState::Full);
        let recorded = handoff.ops.items().to_vec();

        let pure = handoff_step(handoff.sender, handoff.receiver, HandoffEvent::Transfer);
        match pure {
            HandoffStep::Refused { reason, .. } => {
                assert!(reason.contains("receiver does not offer it"));
            }
            HandoffStep::Accepted { .. } => panic!("transfer into a full receiver must refuse"),
        }
        assert!(!handoff.offer(HandoffEvent::Transfer));
        assert_eq!(handoff.sender, SenderState::Holding);
        assert_eq!(handoff.receiver, ReceiverState::Full);
        assert_eq!(handoff.ops.items(), recorded.as_slice());
    }
}
