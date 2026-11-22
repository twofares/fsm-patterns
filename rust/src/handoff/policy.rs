//! Machine: alphabetised parallel composition of two partial participants.
//!
//! Sender alphabet: Load, Transfer. Receiver alphabet: Transfer, Drain.
//! Transfer is shared, so both must offer it. Load and Drain stay one-sided.
//! `HandoffStep::Refused` has no domain field.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, CrossCuttingEffect,
};

/// Sender starts here. The receiver starts at [`ReceiverState::Empty`].
pub const INITIAL_SENDER: SenderState = SenderState::Idle;

/// Receiver starts here. The sender starts at [`SenderState::Idle`].
pub const INITIAL_RECEIVER: ReceiverState = ReceiverState::Empty;

/// Closed set of sender modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderState {
    Idle,
    Holding,
}

impl SenderState {
    pub fn label(self) -> &'static str {
        match self {
            SenderState::Idle => "Idle",
            SenderState::Holding => "Holding",
        }
    }
}

/// Closed set of receiver modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverState {
    Empty,
    Full,
}

impl ReceiverState {
    pub fn label(self) -> &'static str {
        match self {
            ReceiverState::Empty => "Empty",
            ReceiverState::Full => "Full",
        }
    }
}

/// Union of the two alphabets. Membership, not this enum alone, decides who must agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffEvent {
    Load,
    Transfer,
    Drain,
}

impl HandoffEvent {
    pub fn label(self) -> &'static str {
        match self {
            HandoffEvent::Load => "Load",
            HandoffEvent::Transfer => "Transfer",
            HandoffEvent::Drain => "Drain",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant.
/// Sender intents are declared before receiver intents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffEffect {
    Stage,
    Send,
    Receive,
    Store,
}

impl HandoffEffect {
    pub fn label(self) -> &'static str {
        match self {
            HandoffEffect::Stage => "Stage",
            HandoffEffect::Send => "Send",
            HandoffEffect::Receive => "Receive",
            HandoffEffect::Store => "Store",
        }
    }

    pub fn export_label(self) -> String {
        self.label().to_string()
    }
}

/// Which alphabets contained the event on an accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Participation {
    Shared,
    SenderOnly,
    ReceiverOnly,
}

/// Joint pure result. `Refused` has no domain field, so a derived refusal cannot name I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffStep {
    Accepted {
        participation: Participation,
        sender: SenderState,
        receiver: ReceiverState,
        cross_cutting: Vec<CrossCuttingEffect>,
        domain: Vec<HandoffEffect>,
    },
    Refused {
        reason: String,
        sender: SenderState,
        receiver: ReceiverState,
        cross_cutting: Vec<CrossCuttingEffect>,
    },
}

pub fn sender_alphabet() -> &'static [HandoffEvent] {
    &[HandoffEvent::Load, HandoffEvent::Transfer]
}

pub fn receiver_alphabet() -> &'static [HandoffEvent] {
    &[HandoffEvent::Transfer, HandoffEvent::Drain]
}

pub fn configuration_label(sender: SenderState, receiver: ReceiverState) -> String {
    format!("sender={}, receiver={}", sender.label(), receiver.label())
}

/// Alphabetised parallel step.
///
/// Use this when every participant that names the event must offer it. A shared
/// event advances both sides, or neither. A private event advances only the
/// participant whose alphabet contains it. A single menu, a state tree, and an
/// outside container guard do not derive that agreement.
pub fn handoff_step(
    sender: SenderState,
    receiver: ReceiverState,
    event: HandoffEvent,
) -> HandoffStep {
    let sender_in = sender_alphabet().contains(&event);
    let receiver_in = receiver_alphabet().contains(&event);
    let sender_move = if sender_in {
        sender_offer(sender, event)
    } else {
        None
    };
    let receiver_move = if receiver_in {
        receiver_offer(receiver, event)
    } else {
        None
    };
    match (sender_in, receiver_in) {
        (true, true) => match (sender_move, receiver_move) {
            (Some((next_sender, sender_domain)), Some((next_receiver, receiver_domain))) => accept(
                Participation::Shared,
                sender,
                receiver,
                next_sender,
                next_receiver,
                event,
                join_domain(sender_domain, receiver_domain),
            ),
            (sender_hit, receiver_hit) => refuse(
                sender,
                receiver,
                event,
                &format!(
                    "shared event {} refused; {}",
                    event.label(),
                    missing(sender_hit.is_some(), receiver_hit.is_some())
                ),
            ),
        },
        (true, false) => match sender_move {
            Some((next_sender, sender_domain)) => accept(
                Participation::SenderOnly,
                sender,
                receiver,
                next_sender,
                receiver,
                event,
                sender_domain,
            ),
            None => refuse(
                sender,
                receiver,
                event,
                &format!(
                    "private event {} refused; sender does not offer it",
                    event.label()
                ),
            ),
        },
        (false, true) => match receiver_move {
            Some((next_receiver, receiver_domain)) => accept(
                Participation::ReceiverOnly,
                sender,
                receiver,
                sender,
                next_receiver,
                event,
                receiver_domain,
            ),
            None => refuse(
                sender,
                receiver,
                event,
                &format!(
                    "private event {} refused; receiver does not offer it",
                    event.label()
                ),
            ),
        },
        (false, false) => refuse(
            sender,
            receiver,
            event,
            &format!("event {} is in neither alphabet; refused", event.label()),
        ),
    }
}

fn sender_offer(
    state: SenderState,
    event: HandoffEvent,
) -> Option<(SenderState, Vec<HandoffEffect>)> {
    match (state, event) {
        (SenderState::Idle, HandoffEvent::Load) => {
            Some((SenderState::Holding, vec![HandoffEffect::Stage]))
        }
        (SenderState::Holding, HandoffEvent::Transfer) => {
            Some((SenderState::Idle, vec![HandoffEffect::Send]))
        }
        (SenderState::Idle, HandoffEvent::Transfer | HandoffEvent::Drain) => None,
        (SenderState::Holding, HandoffEvent::Load | HandoffEvent::Drain) => None,
    }
}

fn receiver_offer(
    state: ReceiverState,
    event: HandoffEvent,
) -> Option<(ReceiverState, Vec<HandoffEffect>)> {
    match (state, event) {
        (ReceiverState::Empty, HandoffEvent::Transfer) => {
            Some((ReceiverState::Full, vec![HandoffEffect::Receive]))
        }
        (ReceiverState::Full, HandoffEvent::Drain) => {
            Some((ReceiverState::Empty, vec![HandoffEffect::Store]))
        }
        (ReceiverState::Empty, HandoffEvent::Load | HandoffEvent::Drain) => None,
        (ReceiverState::Full, HandoffEvent::Load | HandoffEvent::Transfer) => None,
    }
}

fn join_domain(
    sender_domain: Vec<HandoffEffect>,
    receiver_domain: Vec<HandoffEffect>,
) -> Vec<HandoffEffect> {
    sender_domain.into_iter().chain(receiver_domain).collect()
}

fn missing(sender_offers: bool, receiver_offers: bool) -> &'static str {
    match (sender_offers, receiver_offers) {
        (false, false) => "sender and receiver do not offer it",
        (false, true) => "sender does not offer it",
        (true, false) => "receiver does not offer it",
        (true, true) => "a participant does not offer it",
    }
}

fn accept(
    participation: Participation,
    from_sender: SenderState,
    from_receiver: ReceiverState,
    sender: SenderState,
    receiver: ReceiverState,
    event: HandoffEvent,
    domain: Vec<HandoffEffect>,
) -> HandoffStep {
    HandoffStep::Accepted {
        participation,
        sender,
        receiver,
        cross_cutting: accept_transition_cross_cutting(
            "Handoff",
            &configuration_label(from_sender, from_receiver),
            event.label(),
            &configuration_label(sender, receiver),
            vec![metric_inc("handoff.accept")],
        ),
        domain,
    }
}

fn refuse(
    sender: SenderState,
    receiver: ReceiverState,
    event: HandoffEvent,
    reason: &str,
) -> HandoffStep {
    HandoffStep::Refused {
        cross_cutting: refuse_cross_cutting(
            "Handoff",
            &configuration_label(sender, receiver),
            event.label(),
            reason,
            "handoff.refuse",
            "handoff.refuse",
            reason,
        ),
        reason: reason.to_string(),
        sender,
        receiver,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_transfer_from_idle_is_a_derived_refusal_with_no_domain() {
        let refused = handoff_step(INITIAL_SENDER, INITIAL_RECEIVER, HandoffEvent::Transfer);
        match refused {
            HandoffStep::Refused {
                reason,
                sender,
                receiver,
                cross_cutting,
            } => {
                assert_eq!(sender, INITIAL_SENDER);
                assert_eq!(receiver, INITIAL_RECEIVER);
                assert_eq!(
                    reason,
                    "shared event Transfer refused; sender does not offer it"
                );
                assert!(cross_cutting
                    .iter()
                    .any(|effect| { effect.export_label() == "Metric.Inc(handoff.refuse)" }));
            }
            HandoffStep::Accepted { .. } => panic!("transfer while idle must refuse"),
        }
    }

    #[test]
    fn private_load_from_idle_advances_only_the_sender() {
        let step = handoff_step(INITIAL_SENDER, INITIAL_RECEIVER, HandoffEvent::Load);
        match step {
            HandoffStep::Accepted {
                participation,
                sender,
                receiver,
                domain,
                ..
            } => {
                assert_eq!(participation, Participation::SenderOnly);
                assert_eq!(sender, SenderState::Holding);
                assert_eq!(receiver, INITIAL_RECEIVER);
                assert_eq!(domain, vec![HandoffEffect::Stage]);
            }
            HandoffStep::Refused { .. } => panic!("load while idle must accept"),
        }
    }

    #[test]
    fn shared_transfer_after_load_advances_both_in_sender_then_receiver_order() {
        let loaded = handoff_step(INITIAL_SENDER, INITIAL_RECEIVER, HandoffEvent::Load);
        let HandoffStep::Accepted {
            sender, receiver, ..
        } = loaded
        else {
            panic!("load while idle must accept");
        };
        let step = handoff_step(sender, receiver, HandoffEvent::Transfer);
        match step {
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
    }
}
