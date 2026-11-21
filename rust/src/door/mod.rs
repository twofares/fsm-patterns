//! Live door. Refusals apply cross-cutting only: no actuator, no assign.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::{apply_accepted, apply_refusal};
use crate::effect::CrossCuttingEnv;

use policy::{
    guard_refusal, latch_step, swing_step, DoorEvent, LatchEffect, LatchEvent, LatchState,
    SwingEffect, SwingEvent, SwingState,
};

/// Where intents become writes; a second device is a second field, not a port trait.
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

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_latch(domain: &[LatchEffect], port: &mut RecordingBag<DoorActuator>) {
    for effect in domain {
        let actuator = match effect {
            LatchEffect::EnergizeStrike => DoorActuator::EnergizeStrike,
            LatchEffect::EngageDeadbolt => DoorActuator::EngageDeadbolt,
        };
        port.record(actuator);
    }
}

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_swing(domain: &[SwingEffect], port: &mut RecordingBag<DoorActuator>) {
    for effect in domain {
        match effect {
            SwingEffect::SoundChime => port.record(DoorActuator::SoundChime),
        }
    }
}

/// Owns the current mode, `CrossCuttingEnv`, and the ports; the transition match stays in `policy`.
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

    /// Non-empty `guard_refusal` goes through `apply_refusal` (cross-cutting only,
    /// no assign, no actuator). Otherwise `apply_accepted` on the region step.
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
