//! Live traffic light. `handle` assigns, applies cross-cutting, then domain
//! (cancel / arm / lamp) through `apply_accepted`. After the external step,
//! it drains ε and applies each microstep the same way.

pub mod policy;

use crate::automatic::{drain_automatic, DEFAULT_MAX_MICROSTEPS};
use crate::bag::RecordingBag;
use crate::boundary::apply_accepted;
use crate::effect::{CrossCuttingEnv, StepResult};
use crate::timer::{TimerPort, VirtualClock};

use policy::{
    automatic_step, light_event_from_timer_key, step, LightEffect, LightEvent, LightState,
};

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_light(
    domain: &[LightEffect],
    lamp: &mut RecordingBag<String>,
    timers: &mut TimerPort,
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
    pub timers: TimerPort,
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

    /// `apply_accepted` assigns, then cross-cutting, then domain.
    /// This method then drains ε and applies each microstep the same way.
    pub fn handle(&mut self, event: LightEvent) -> LightState {
        let result = step(self.state, event);
        self.apply_step(&result);
        let drained = drain_automatic(
            self.state,
            |state| automatic_step(*state),
            |micro| micro.next,
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .unwrap_or_else(|err| panic!("traffic light automatic drain failed: {err}"));
        for micro in &drained.microsteps {
            self.apply_step(micro);
        }
        self.state
    }

    pub fn fire_due_timeouts(&mut self) -> Vec<LightEvent> {
        let due = self.timers.poll_due();
        let mut fired = Vec::new();
        for timeout in due {
            let event = light_event_from_timer_key(&timeout.event_key)
                .unwrap_or_else(|| panic!("unknown timer eventKey={}", timeout.event_key));
            self.handle(event);
            fired.push(event);
        }
        fired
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
        light.handle(LightEvent::Tick);
        assert_eq!(light.state, LightState::Green);
        assert_eq!(light.lamp.items(), &["Green".to_string()]);
        light.clock.advance(DWELL_GREEN_MS);
        let fired = light.fire_due_timeouts();
        assert_eq!(fired, vec![LightEvent::DwellElapsed]);
        assert_ne!(light.state, LightState::Green);
        assert_eq!(light.state, LightState::Yellow);
        light.handle(LightEvent::Emergency);
        assert_eq!(light.state, LightState::Red);
        let pending = light.timers.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, LIGHT_DWELL_ID);
        assert_eq!(pending[0].due_at_ms, light.clock.now_ms() + DWELL_RED_MS);
        assert!(light.lamp.items().contains(&"Flash".to_string()));
        assert!(light.lamp.items().contains(&"Red".to_string()));
    }
}
