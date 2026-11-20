//! Traffic light: total flat machine, dwell timers, Flash then an eventless step to Red.
//!
//! `step` and `automatic_step` only return data. `TrafficLight::handle` assigns,
//! applies cross-cutting, then domain (cancel / arm / lamp) through `apply_accepted`.
//! After the external step, it drains ε and applies each microstep the same way.

use crate::automatic::{drain_automatic, DEFAULT_MAX_MICROSTEPS};
use crate::bag::RecordingBag;
use crate::boundary::apply_accepted;
use crate::effect::{
    accept_transition_cross_cutting, metric_inc, trace_span, CrossCuttingEnv, StepResult,
    TimerIntent,
};
use crate::timer::{TimerPort, VirtualClock};

pub const LIGHT_DWELL_ID: &str = "light.dwell";
pub const DWELL_RED_MS: u64 = 30_000;
pub const DWELL_GREEN_MS: u64 = 25_000;
pub const DWELL_YELLOW_MS: u64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightState {
    Red,
    Green,
    Yellow,
    Flash,
}

impl LightState {
    pub fn label(self) -> &'static str {
        match self {
            LightState::Red => "Red",
            LightState::Green => "Green",
            LightState::Yellow => "Yellow",
            LightState::Flash => "Flash",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightEvent {
    Tick,
    Emergency,
    DwellElapsed,
}

impl LightEvent {
    pub fn label(self) -> &'static str {
        match self {
            LightEvent::Tick => "Tick",
            LightEvent::Emergency => "Emergency",
            LightEvent::DwellElapsed => "DwellElapsed",
        }
    }
}

pub fn light_event_from_timer_key(event_key: &str) -> Option<LightEvent> {
    if event_key == LightEvent::DwellElapsed.label() {
        Some(LightEvent::DwellElapsed)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LightEffect {
    DriveLamp { color_label: String },
    Timer(TimerIntent),
}

impl LightEffect {
    pub fn export_label(&self) -> String {
        match self {
            LightEffect::DriveLamp { color_label } => format!("DriveLamp({color_label})"),
            LightEffect::Timer(intent) => intent.export_label(),
        }
    }
}

pub fn dwell_ms_for(state: LightState) -> Option<u64> {
    match state {
        LightState::Red => Some(DWELL_RED_MS),
        LightState::Green => Some(DWELL_GREEN_MS),
        LightState::Yellow => Some(DWELL_YELLOW_MS),
        LightState::Flash => None,
    }
}

fn cancel_dwell() -> LightEffect {
    LightEffect::Timer(TimerIntent::Cancel {
        id: LIGHT_DWELL_ID.to_string(),
    })
}

fn arm_dwell(for_state: LightState) -> LightEffect {
    let ms = dwell_ms_for(for_state).unwrap_or_else(|| panic!("no dwell for {for_state:?}"));
    LightEffect::Timer(TimerIntent::Arm {
        id: LIGHT_DWELL_ID.to_string(),
        delay_ms: ms,
        event_key: LightEvent::DwellElapsed.label().to_string(),
    })
}

pub fn domain_enter_dwell_color(color: LightState) -> Vec<LightEffect> {
    vec![
        cancel_dwell(),
        arm_dwell(color),
        LightEffect::DriveLamp {
            color_label: color.label().to_string(),
        },
    ]
}

pub fn domain_enter_flash() -> Vec<LightEffect> {
    vec![
        cancel_dwell(),
        LightEffect::DriveLamp {
            color_label: LightState::Flash.label().to_string(),
        },
    ]
}

pub fn transition(state: LightState, event: LightEvent) -> LightState {
    match event {
        LightEvent::Tick | LightEvent::DwellElapsed => match state {
            LightState::Red => LightState::Green,
            LightState::Green => LightState::Yellow,
            LightState::Yellow => LightState::Red,
            LightState::Flash => LightState::Flash,
        },
        LightEvent::Emergency => LightState::Flash,
    }
}

pub fn step(state: LightState, event: LightEvent) -> StepResult<LightState, LightEffect> {
    let next = transition(state, event);
    let extras = match event {
        LightEvent::Tick | LightEvent::DwellElapsed => vec![metric_inc("light.ticks")],
        LightEvent::Emergency => {
            vec![trace_span(
                "light.emergency",
                Some("emergency interrupt → Flash"),
            )]
        }
    };
    let domain = match next {
        LightState::Flash => domain_enter_flash(),
        LightState::Red | LightState::Green | LightState::Yellow => domain_enter_dwell_color(next),
    };
    StepResult {
        next,
        cross_cutting: accept_transition_cross_cutting(
            "TrafficLight",
            state.label(),
            event.label(),
            next.label(),
            extras,
        ),
        domain,
    }
}

pub fn automatic_step(state: LightState) -> Option<StepResult<LightState, LightEffect>> {
    match state {
        LightState::Flash => {
            let next = LightState::Red;
            Some(StepResult {
                next,
                cross_cutting: accept_transition_cross_cutting(
                    "TrafficLight",
                    state.label(),
                    "ε",
                    next.label(),
                    vec![metric_inc("light.completion")],
                ),
                domain: domain_enter_dwell_color(next),
            })
        }
        LightState::Red | LightState::Green | LightState::Yellow => None,
    }
}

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
    use super::*;

    #[test]
    fn pure_tick_and_dwell_cycle_and_emergency_goes_to_flash() {
        assert_eq!(
            transition(LightState::Red, LightEvent::Tick),
            LightState::Green
        );
        assert_eq!(
            transition(LightState::Green, LightEvent::DwellElapsed),
            LightState::Yellow
        );
        assert_eq!(
            transition(LightState::Yellow, LightEvent::Tick),
            LightState::Red
        );
        assert_eq!(
            transition(LightState::Green, LightEvent::Emergency),
            LightState::Flash
        );
        assert_eq!(
            transition(LightState::Flash, LightEvent::Tick),
            LightState::Flash
        );
        assert!(automatic_step(LightState::Red).is_none());
        let epsilon = automatic_step(LightState::Flash).expect("flash completes");
        assert_eq!(epsilon.next, LightState::Red);
        let labels = epsilon.export_labels(LightEffect::export_label);
        assert!(labels.iter().any(|l| l == "Metric.Inc(light.completion)"));
        assert!(labels
            .iter()
            .any(|l| l == "Timer.Arm(light.dwell,30000ms,DwellElapsed)"));
    }

    #[test]
    fn pure_emergency_cancels_and_does_not_arm() {
        let labels =
            step(LightState::Green, LightEvent::Emergency).export_labels(LightEffect::export_label);
        assert!(labels.iter().any(|l| l == "Timer.Cancel(light.dwell)"));
        assert!(!labels.iter().any(|l| l.starts_with("Timer.Arm")));
    }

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
