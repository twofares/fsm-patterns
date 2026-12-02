//! Machine: orthogonal. Each region is flat (total). Container guards are partial.
//!
//! Door: Latch and Swing run at the same time. Each region is total.
//! The container refuses Open while locked and Lock while the swing is open.
//! `guard_refusal` is cross-cutting only.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, CrossCuttingEffect,
    StepResult,
};

/// Closed set of modes the step matches on; `label` is for logs and tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatchState {
    Locked,
    Unlocked,
}

impl LatchState {
    pub fn label(self) -> &'static str {
        match self {
            LatchState::Locked => "Locked",
            LatchState::Unlocked => "Unlocked",
        }
    }
}

/// Closed alphabet for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatchEvent {
    Lock,
    Unlock,
}

impl LatchEvent {
    pub fn label(self) -> &'static str {
        match self {
            LatchEvent::Lock => "Lock",
            LatchEvent::Unlock => "Unlock",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatchEffect {
    EnergizeStrike,
    EngageDeadbolt,
}

impl LatchEffect {
    pub fn export_label(&self) -> String {
        match self {
            LatchEffect::EnergizeStrike => "EnergizeStrike".to_string(),
            LatchEffect::EngageDeadbolt => "EngageDeadbolt".to_string(),
        }
    }
}

/// Closed set of modes the step matches on; `label` is for logs and tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwingState {
    Closed,
    Open,
}

impl SwingState {
    pub fn label(self) -> &'static str {
        match self {
            SwingState::Closed => "Closed",
            SwingState::Open => "Open",
        }
    }
}

/// Closed alphabet for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwingEvent {
    OpenDoor,
    CloseDoor,
}

impl SwingEvent {
    pub fn label(self) -> &'static str {
        match self {
            SwingEvent::OpenDoor => "OpenDoor",
            SwingEvent::CloseDoor => "CloseDoor",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwingEffect {
    SoundChime,
}

impl SwingEffect {
    pub fn export_label(&self) -> String {
        match self {
            SwingEffect::SoundChime => "SoundChime".to_string(),
        }
    }
}

/// Closed alphabet for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorEvent {
    Latch(LatchEvent),
    Swing(SwingEvent),
}

impl DoorEvent {
    pub fn label(self) -> &'static str {
        match self {
            DoorEvent::Latch(LatchEvent::Unlock) => "Unlock",
            DoorEvent::Latch(LatchEvent::Lock) => "Lock",
            DoorEvent::Swing(SwingEvent::OpenDoor) => "Open",
            DoorEvent::Swing(SwingEvent::CloseDoor) => "Close",
        }
    }
}

pub fn latch_step(state: LatchState, event: LatchEvent) -> StepResult<LatchState, LatchEffect> {
    let next = match event {
        LatchEvent::Lock => LatchState::Locked,
        LatchEvent::Unlock => LatchState::Unlocked,
    };
    let (domain, metric_name) = match event {
        LatchEvent::Unlock => (LatchEffect::EnergizeStrike, "door.latch.unlock"),
        LatchEvent::Lock => (LatchEffect::EngageDeadbolt, "door.latch.lock"),
    };
    StepResult {
        next,
        cross_cutting: accept_transition_cross_cutting(
            "Latch",
            state.label(),
            event.label(),
            next.label(),
            vec![metric_inc(metric_name)],
        ),
        domain: vec![domain],
    }
}

pub fn swing_step(state: SwingState, event: SwingEvent) -> StepResult<SwingState, SwingEffect> {
    let next = match event {
        SwingEvent::OpenDoor => SwingState::Open,
        SwingEvent::CloseDoor => SwingState::Closed,
    };
    let (domain, extras) = match event {
        SwingEvent::OpenDoor => (
            vec![SwingEffect::SoundChime],
            vec![metric_inc("door.swing.open")],
        ),
        SwingEvent::CloseDoor => (Vec::new(), Vec::new()),
    };
    StepResult {
        next,
        cross_cutting: accept_transition_cross_cutting(
            "Swing",
            state.label(),
            event.label(),
            next.label(),
            extras,
        ),
        domain,
    }
}

/// `Some` is a cross-cutting refusal. `None` means the region step runs.
/// There is no successor and no actuator intent on a refusal.
pub fn guard_refusal(
    event: DoorEvent,
    latch: LatchState,
    swing: SwingState,
) -> Option<Vec<CrossCuttingEffect>> {
    let config = format!("latch={}, swing={}", latch.label(), swing.label());
    match event {
        DoorEvent::Swing(SwingEvent::OpenDoor) if latch == LatchState::Locked => {
            let reason = "cannot open while locked";
            Some(refuse_cross_cutting(
                "DoorSystem",
                &config,
                event.label(),
                reason,
                "door.refuse",
                "door.policy",
                reason,
            ))
        }
        DoorEvent::Latch(LatchEvent::Lock) if swing == SwingState::Open => {
            let reason = "cannot lock while door is open";
            Some(refuse_cross_cutting(
                "DoorSystem",
                &config,
                event.label(),
                reason,
                "door.refuse",
                "door.policy",
                reason,
            ))
        }
        DoorEvent::Swing(SwingEvent::OpenDoor) => None,
        DoorEvent::Latch(LatchEvent::Lock) => None,
        DoorEvent::Latch(LatchEvent::Unlock) => None,
        DoorEvent::Swing(SwingEvent::CloseDoor) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_while_locked_is_some_and_unlock_is_none() {
        let refused = guard_refusal(
            DoorEvent::Swing(SwingEvent::OpenDoor),
            LatchState::Locked,
            SwingState::Closed,
        );
        let Some(effects) = refused else {
            panic!("open while locked must refuse");
        };
        let labels: Vec<_> = effects
            .iter()
            .map(CrossCuttingEffect::export_label)
            .collect();
        assert!(labels.iter().any(|label| label == "Audit.LogRefusal"));
        assert!(labels
            .iter()
            .any(|label| label == "Metric.Inc(door.refuse)"));
        assert!(labels
            .iter()
            .any(|label| label == "Trace.Span(door.policy,cannot open while locked)"));
        assert!(guard_refusal(
            DoorEvent::Latch(LatchEvent::Unlock),
            LatchState::Locked,
            SwingState::Closed
        )
        .is_none());
        assert!(guard_refusal(
            DoorEvent::Latch(LatchEvent::Lock),
            LatchState::Unlocked,
            SwingState::Open
        )
        .is_some());
    }

    #[test]
    fn door_event_labels_preserve_container_labels() {
        assert_eq!(DoorEvent::Latch(LatchEvent::Unlock).label(), "Unlock");
        assert_eq!(DoorEvent::Latch(LatchEvent::Lock).label(), "Lock");
        assert_eq!(DoorEvent::Swing(SwingEvent::OpenDoor).label(), "Open");
        assert_eq!(DoorEvent::Swing(SwingEvent::CloseDoor).label(), "Close");
    }
}
