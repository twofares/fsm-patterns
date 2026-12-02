//! Machine: flat (total), timers, automatic (ε).
//!
//! Live traffic light. `handle` drains ε from the successor before it applies.
//! `Err(DrainFailure)` leaves the light unchanged.

pub mod policy;

use crate::automatic::{drain_automatic, DrainFailure, DEFAULT_MAX_MICROSTEPS};
use crate::bag::RecordingBag;
use crate::boundary::apply_accepted;
use crate::effect::{CrossCuttingEnv, StepResult};
use crate::timer::{TimerPort, VirtualClock};

use policy::{automatic_step, step, LightEffect, LightEvent, LightState};

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_light(
    domain: &[LightEffect],
    lamp: &mut RecordingBag<String>,
    timers: &mut TimerPort<LightEvent>,
) {
    for effect in domain {
        match effect {
            LightEffect::DriveLamp { color_label } => lamp.record(color_label.clone()),
            LightEffect::Timer(intent) => timers.apply(intent),
        }
    }
}

/// Owns the current mode, `CrossCuttingEnv`, and the ports; the transition match stays in `policy`.
pub struct TrafficLight {
    pub state: LightState,
    pub cross_cutting: CrossCuttingEnv,
    pub lamp: RecordingBag<String>,
    pub clock: VirtualClock,
    pub timers: TimerPort<LightEvent>,
}

impl TrafficLight {
    pub fn new() -> Self {
        let clock = VirtualClock::new();
        let timers = TimerPort::new(clock.share());
        Self {
            state: LightState::Red,
            cross_cutting: CrossCuttingEnv::new(),
            lamp: RecordingBag::new(),
            clock,
            timers,
        }
    }

    /// Drains ε from the successor, then applies the external step and each microstep.
    /// `Err` applies nothing.
    pub fn handle(&mut self, event: LightEvent) -> Result<LightState, DrainFailure> {
        let result = step(self.state, event);
        let drained = drain_automatic(
            result.next,
            |state| automatic_step(*state),
            |micro| micro.next,
            true,
            DEFAULT_MAX_MICROSTEPS,
        )?;
        self.apply_step(&result);
        for micro in &drained.microsteps {
            self.apply_step(micro);
        }
        Ok(self.state)
    }

    pub fn fire_due_timeouts(&mut self) -> Result<Vec<LightEvent>, DrainFailure> {
        let mut due = self.timers.poll_due().into_iter();
        let mut fired = Vec::new();
        while let Some(timeout) = due.next() {
            let event = timeout.event;
            if let Err(err) = self.handle(event) {
                self.timers.put_back(std::iter::once(timeout).chain(due));
                return Err(err);
            }
            fired.push(event);
        }
        Ok(fired)
    }

    fn apply_step(&mut self, result: &StepResult<LightState, LightEffect>) {
        let TrafficLight {
            state,
            cross_cutting,
            lamp,
            timers,
            ..
        } = self;
        apply_accepted(
            result,
            cross_cutting,
            lamp,
            |domain, lamp| apply_domain_light(domain, lamp, timers),
            |next| *state = *next,
        );
    }
}

impl Default for TrafficLight {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::policy::{DWELL_GREEN_MS, DWELL_RED_MS, LIGHT_DWELL_ID};
    use super::*;

    #[test]
    fn green_dwell_fire_leaves_yellow_and_emergency_rearms_red() {
        let mut light = TrafficLight::new();
        assert!(light.timers.pending().is_empty(), "no arm on construction");
        light.handle(LightEvent::Tick).expect("drain");
        assert_eq!(light.state, LightState::Green);
        assert_eq!(light.lamp.items(), &["Green".to_string()]);
        light.clock.advance(DWELL_GREEN_MS);
        let fired = light.fire_due_timeouts().expect("drain");
        assert_eq!(fired, vec![LightEvent::DwellElapsed]);
        assert_ne!(light.state, LightState::Green);
        assert_eq!(light.state, LightState::Yellow);
        light.handle(LightEvent::Emergency).expect("drain");
        assert_eq!(light.state, LightState::Red);
        let pending = light.timers.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, LIGHT_DWELL_ID);
        assert_eq!(pending[0].due_at_ms, light.clock.now_ms() + DWELL_RED_MS);
        assert!(light.lamp.items().contains(&"Flash".to_string()));
        assert!(light.lamp.items().contains(&"Red".to_string()));
    }
}
