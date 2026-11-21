//! Traffic light: total flat machine, dwell timers, Flash then an eventless step to Red.
//!
//! `step` and `automatic_step` only return data.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, trace_span, StepResult, TimerIntent,
};

pub const LIGHT_DWELL_ID: &str = "light.dwell";
pub const DWELL_RED_MS: u64 = 30_000;
pub const DWELL_GREEN_MS: u64 = 25_000;
pub const DWELL_YELLOW_MS: u64 = 5_000;

/// Closed set of modes the step matches on; `label` is for logs and tables.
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

/// Closed alphabet for this machine.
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

/// Intents the boundary performs, with no cross-cutting variant; arm and cancel are a `TimerIntent` variant, not a third list.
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

/// Total step. Returns the next color, cross-cutting, and domain intents.
/// Does not take a port or a clock. `TrafficLight::handle` applies the result.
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

/// Eventless total step: Flash to Red, both lists. No port or clock.
/// Returns `None` when no edge remains. `TrafficLight::handle` applies the result.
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
}
