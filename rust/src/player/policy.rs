//! Machine: CSP / partial, timers.
//!
//! Player menu and domain lists. `step_offer` returns data. It does not load a
//! session or touch a clock.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, OfferOutcome, TimerIntent,
};

pub const PLAYER_TRACK_TIMER_ID: &str = "player.track";
pub const TRACK_DURATION_MS: u64 = 180_000;

/// Closed set of modes the step matches on; `label` is for logs and tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerState {
    Idle,
    Playing,
    Paused,
}

impl PlayerState {
    pub fn label(self) -> &'static str {
        match self {
            PlayerState::Idle => "Idle",
            PlayerState::Playing => "Playing",
            PlayerState::Paused => "Paused",
        }
    }
}

/// Closed alphabet for this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerEvent {
    Play,
    Pause,
    Resume,
    Skip,
    TrackEnded,
}

impl PlayerEvent {
    pub fn label(self) -> &'static str {
        match self {
            PlayerEvent::Play => "Play",
            PlayerEvent::Pause => "Pause",
            PlayerEvent::Resume => "Resume",
            PlayerEvent::Skip => "Skip",
            PlayerEvent::TrackEnded => "TrackEnded",
        }
    }
}

/// The command delivered on accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThinPlayerCommand {
    Play,
    Pause,
    Unpause,
    Next,
}

impl ThinPlayerCommand {
    pub fn label(self) -> &'static str {
        match self {
            ThinPlayerCommand::Play => "Play",
            ThinPlayerCommand::Pause => "Pause",
            ThinPlayerCommand::Unpause => "Unpause",
            ThinPlayerCommand::Next => "Next",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant; arm and cancel are a `TimerIntent` variant, not a third list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerEffect {
    Remote(ThinPlayerCommand),
    Timer(TimerIntent<PlayerEvent>),
}

impl PlayerEffect {
    pub fn export_label(&self) -> String {
        match self {
            PlayerEffect::Remote(command) => format!("Remote.{}", command.label()),
            PlayerEffect::Timer(intent) => intent.export_label(|event| event.label().to_string()),
        }
    }
}

fn cancel_track() -> PlayerEffect {
    PlayerEffect::Timer(TimerIntent::Cancel {
        id: PLAYER_TRACK_TIMER_ID.to_string(),
    })
}

fn arm_track() -> PlayerEffect {
    PlayerEffect::Timer(TimerIntent::Arm {
        id: PLAYER_TRACK_TIMER_ID.to_string(),
        delay_ms: TRACK_DURATION_MS,
        event: PlayerEvent::TrackEnded,
    })
}

pub fn domain_start_playback() -> Vec<PlayerEffect> {
    vec![
        cancel_track(),
        arm_track(),
        PlayerEffect::Remote(ThinPlayerCommand::Play),
    ]
}

pub fn domain_pause() -> Vec<PlayerEffect> {
    vec![
        cancel_track(),
        PlayerEffect::Remote(ThinPlayerCommand::Pause),
    ]
}

pub fn domain_resume() -> Vec<PlayerEffect> {
    vec![
        cancel_track(),
        arm_track(),
        PlayerEffect::Remote(ThinPlayerCommand::Unpause),
    ]
}

pub fn domain_advance_track() -> Vec<PlayerEffect> {
    vec![
        cancel_track(),
        arm_track(),
        PlayerEffect::Remote(ThinPlayerCommand::Next),
    ]
}

pub fn domain_skip_from_paused() -> Vec<PlayerEffect> {
    vec![
        cancel_track(),
        arm_track(),
        PlayerEffect::Remote(ThinPlayerCommand::Next),
        PlayerEffect::Remote(ThinPlayerCommand::Unpause),
    ]
}

fn accepted(state: PlayerState, event: PlayerEvent) -> Option<(PlayerState, Vec<PlayerEffect>)> {
    match (state, event) {
        (PlayerState::Idle, PlayerEvent::Play) => {
            Some((PlayerState::Playing, domain_start_playback()))
        }
        (PlayerState::Playing, PlayerEvent::Pause) => Some((PlayerState::Paused, domain_pause())),
        (PlayerState::Playing, PlayerEvent::Skip | PlayerEvent::TrackEnded) => {
            Some((PlayerState::Playing, domain_advance_track()))
        }
        (PlayerState::Paused, PlayerEvent::Resume) => Some((PlayerState::Playing, domain_resume())),
        (PlayerState::Paused, PlayerEvent::Skip) => {
            Some((PlayerState::Playing, domain_skip_from_paused()))
        }
        (
            PlayerState::Idle,
            PlayerEvent::Pause | PlayerEvent::Resume | PlayerEvent::Skip | PlayerEvent::TrackEnded,
        ) => None,
        (PlayerState::Playing, PlayerEvent::Play | PlayerEvent::Resume) => None,
        (PlayerState::Paused, PlayerEvent::Play | PlayerEvent::Pause | PlayerEvent::TrackEnded) => {
            None
        }
    }
}

pub fn menu(state: PlayerState) -> Vec<PlayerEvent> {
    [
        PlayerEvent::Play,
        PlayerEvent::Pause,
        PlayerEvent::Resume,
        PlayerEvent::Skip,
        PlayerEvent::TrackEnded,
    ]
    .into_iter()
    .filter(|event| accepted(state, *event).is_some())
    .collect()
}

fn menu_text(events: &[PlayerEvent]) -> String {
    let labels: Vec<&str> = events.iter().map(|e| e.label()).collect();
    format!("[{}]", labels.join(", "))
}

/// Accept carries domain. `OfferOutcome::Refused` has no domain field,
/// so a decline cannot name I/O. `PlayerEngagement::engage` applies the result.
pub fn step_offer(
    state: PlayerState,
    event: PlayerEvent,
) -> OfferOutcome<PlayerState, PlayerEffect> {
    let Some((next, domain)) = accepted(state, event) else {
        let offered = menu(state);
        let reason = format!("event not in current menu {}; refused", menu_text(&offered));
        return OfferOutcome::Refused {
            cross_cutting: refuse_cross_cutting(
                "PlayerControl",
                state.label(),
                event.label(),
                &reason,
                "player.refuse",
                "player.refuse",
                &reason,
            ),
            reason,
            next: state,
        };
    };
    OfferOutcome::Accepted {
        next,
        cross_cutting: accept_transition_cross_cutting(
            "PlayerControl",
            state.label(),
            event.label(),
            next.label(),
            vec![metric_inc("player.accept")],
        ),
        domain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_from_paused_delivers_next_before_unpause() {
        let pure = step_offer(PlayerState::Paused, PlayerEvent::Skip);
        match pure {
            OfferOutcome::Accepted { domain, next, .. } => {
                assert_eq!(next, PlayerState::Playing);
                let labels: Vec<_> = domain.iter().map(PlayerEffect::export_label).collect();
                assert_eq!(
                    labels,
                    vec![
                        "Timer.Cancel(player.track)",
                        "Timer.Arm(player.track,180000ms,TrackEnded)",
                        "Remote.Next",
                        "Remote.Unpause",
                    ]
                );
            }
            OfferOutcome::Refused { .. } => panic!("skip from paused is in the menu"),
        }
    }
}
