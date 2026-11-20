//! Door: Latch and Swing run at the same time. Each region is total.
//! The container refuses Open while locked and Lock while the swing is open.
//! Those refusals apply cross-cutting only: no actuator, no assign.

use crate::bag::RecordingBag;
use crate::boundary::{apply_accepted, apply_refusal};
use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, CrossCuttingEffect,
    CrossCuttingEnv, StepResult,
};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorActuator {
    EnergizeStrike,
    EngageDeadbolt,
    SoundChime,
}

impl DoorActuator {
    pub fn label(self) -> &'static str {
        match self {
            DoorActuator::EnergizeStrike => "EnergizeStrike",
            DoorActuator::EngageDeadbolt => "EngageDeadbolt",
            DoorActuator::SoundChime => "SoundChime",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorEvent {
    Unlock,
    Lock,
    Open,
    Close,
}

impl DoorEvent {
    pub fn label(self) -> &'static str {
        match self {
            DoorEvent::Unlock => "Unlock",
            DoorEvent::Lock => "Lock",
            DoorEvent::Open => "Open",
            DoorEvent::Close => "Close",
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

pub fn apply_domain_latch(domain: &[LatchEffect], port: &mut RecordingBag<DoorActuator>) {
    for effect in domain {
        let actuator = match effect {
            LatchEffect::EnergizeStrike => DoorActuator::EnergizeStrike,
            LatchEffect::EngageDeadbolt => DoorActuator::EngageDeadbolt,
        };
        port.record(actuator);
    }
}

pub fn apply_domain_swing(domain: &[SwingEffect], port: &mut RecordingBag<DoorActuator>) {
    for effect in domain {
        match effect {
            SwingEffect::SoundChime => port.record(DoorActuator::SoundChime),
        }
    }
}

pub fn guard_refusal(
    event: DoorEvent,
    latch: LatchState,
    swing: SwingState,
) -> Vec<CrossCuttingEffect> {
    let config = format!("latch={}, swing={}", latch.label(), swing.label());
    match event {
        DoorEvent::Open if latch == LatchState::Locked => {
            let reason = "cannot open while locked";
            refuse_cross_cutting(
                "DoorSystem",
                &config,
                event.label(),
                reason,
                "door.refuse",
                "door.policy",
                reason,
            )
        }
        DoorEvent::Lock if swing == SwingState::Open => {
            let reason = "cannot lock while door is open";
            refuse_cross_cutting(
                "DoorSystem",
                &config,
                event.label(),
                reason,
                "door.refuse",
                "door.policy",
                reason,
            )
        }
        _ => Vec::new(),
    }
}

pub struct DoorSystem {
    pub cross_cutting: CrossCuttingEnv,
    pub actuators: RecordingBag<DoorActuator>,
    pub latch: LatchState,
    pub swing: SwingState,
}

impl DoorSystem {
    pub fn new() -> Self {
        Self {
            cross_cutting: CrossCuttingEnv::new(),
            actuators: RecordingBag::new(),
            latch: LatchState::Locked,
            swing: SwingState::Closed,
        }
    }

    pub fn configuration(&self) -> String {
        format!("latch={}, swing={}", self.latch.label(), self.swing.label())
    }

    pub fn handle(&mut self, event: DoorEvent) -> bool {
        let refusal = guard_refusal(event, self.latch, self.swing);
        if !refusal.is_empty() {
            apply_refusal(&refusal, &mut self.cross_cutting);
            return false;
        }
        match event {
            DoorEvent::Unlock => {
                let result = latch_step(self.latch, LatchEvent::Unlock);
                let DoorSystem {
                    cross_cutting,
                    actuators,
                    latch,
                    ..
                } = self;
                apply_accepted(
                    &result,
                    cross_cutting,
                    actuators,
                    apply_domain_latch,
                    |next| *latch = *next,
                );
            }
            DoorEvent::Lock => {
                let result = latch_step(self.latch, LatchEvent::Lock);
                let DoorSystem {
                    cross_cutting,
                    actuators,
                    latch,
                    ..
                } = self;
                apply_accepted(
                    &result,
                    cross_cutting,
                    actuators,
                    apply_domain_latch,
                    |next| *latch = *next,
                );
            }
            DoorEvent::Open => {
                let result = swing_step(self.swing, SwingEvent::OpenDoor);
                let DoorSystem {
                    cross_cutting,
                    actuators,
                    swing,
                    ..
                } = self;
                apply_accepted(
                    &result,
                    cross_cutting,
                    actuators,
                    apply_domain_swing,
                    |next| *swing = *next,
                );
            }
            DoorEvent::Close => {
                let result = swing_step(self.swing, SwingEvent::CloseDoor);
                let DoorSystem {
                    cross_cutting,
                    actuators,
                    swing,
                    ..
                } = self;
                apply_accepted(
                    &result,
                    cross_cutting,
                    actuators,
                    apply_domain_swing,
                    |next| *swing = *next,
                );
            }
        }
        true
    }
}

impl Default for DoorSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_while_locked_records_no_actuator_and_unlock_then_open_does() {
        let mut door = DoorSystem::new();
        assert!(!door.handle(DoorEvent::Open));
        assert!(door.actuators.is_empty());
        assert_eq!(door.latch, LatchState::Locked);
        assert_eq!(door.swing, SwingState::Closed);
        assert_eq!(door.cross_cutting.metrics.get("door.refuse"), 1);
        assert!(door
            .cross_cutting
            .traces
            .spans()
            .iter()
            .any(|s| s.starts_with("door.policy:")));

        assert!(door.handle(DoorEvent::Unlock));
        assert!(door.handle(DoorEvent::Open));
        assert_eq!(door.latch, LatchState::Unlocked);
        assert_eq!(door.swing, SwingState::Open);
        assert_eq!(
            door.actuators.items(),
            &[DoorActuator::EnergizeStrike, DoorActuator::SoundChime]
        );
    }

    #[test]
    fn lock_while_open_records_no_actuator() {
        let mut door = DoorSystem::new();
        door.handle(DoorEvent::Unlock);
        door.handle(DoorEvent::Open);
        door.actuators.clear();
        assert!(!door.handle(DoorEvent::Lock));
        assert!(door.actuators.is_empty());
        assert_eq!(door.latch, LatchState::Unlocked);
        assert_eq!(door.swing, SwingState::Open);
        door.handle(DoorEvent::Close);
        assert!(door.handle(DoorEvent::Lock));
        assert_eq!(door.actuators.items(), &[DoorActuator::EngageDeadbolt]);
        assert_eq!(door.latch, LatchState::Locked);
    }
}
