//! Stateless player engagement. One session per instance. No live current-state field.
//!
//! `engage` loads, runs pure `step_offer`, then `apply_offer`: store, cross-cutting,
//! and domain only on accept. Domain delivers thin-player commands and timer intents.
//! A due track-end re-enters `engage` on that same instance. Two instances do not
//! share store, player, or timers. A shared `VirtualClock` is allowed.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::apply_offer;
use crate::effect::{CrossCuttingEnv, OfferOutcome};
use crate::timer::{TimerPort, VirtualClock};

use policy::{
    player_event_from_timer_key, step_offer, PlayerEffect, PlayerEvent, PlayerState,
    ThinPlayerCommand,
};

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_player(
    domain: &[PlayerEffect],
    player: &mut RecordingBag<ThinPlayerCommand>,
    timers: &mut TimerPort,
) {
    for effect in domain {
        match effect {
            PlayerEffect::Remote(command) => player.record(*command),
            PlayerEffect::Timer(intent) => timers.apply(intent),
        }
    }
}

/// This is the mode.
#[derive(Debug, Clone)]
pub struct SessionStore<S> {
    held: Option<S>,
}

impl<S> SessionStore<S> {
    pub fn new() -> Self {
        Self { held: None }
    }

    pub fn load(&self) -> Option<&S> {
        self.held.as_ref()
    }

    pub fn store(&mut self, state: S) {
        self.held = Some(state);
    }

    pub fn is_present(&self) -> bool {
        self.held.is_some()
    }
}

impl<S> Default for SessionStore<S> {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngagementResult {
    pub session_id: String,
    pub accepted: bool,
    pub reason: Option<String>,
    pub previous: PlayerState,
    pub next: PlayerState,
    pub delivered: Vec<ThinPlayerCommand>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueFireResult {
    pub event: PlayerEvent,
    pub result: EngagementResult,
}

/// No current-mode field; owns the store, the player port, and the timer bag.
pub struct PlayerEngagement {
    pub session_id: String,
    pub clock: VirtualClock,
    pub store: SessionStore<PlayerState>,
    pub commands: RecordingBag<ThinPlayerCommand>,
    pub cross_cutting: CrossCuttingEnv,
    pub timers: TimerPort,
    initial: PlayerState,
}

impl PlayerEngagement {
    pub fn new(session_id: impl Into<String>) -> Self {
        Self::with_clock(session_id, VirtualClock::new())
    }

    pub fn with_clock(session_id: impl Into<String>, clock: VirtualClock) -> Self {
        let timers = TimerPort::new(clock.share());
        Self {
            session_id: session_id.into(),
            clock,
            store: SessionStore::new(),
            commands: RecordingBag::new(),
            cross_cutting: CrossCuttingEnv::new(),
            timers,
            initial: PlayerState::Idle,
        }
    }

    pub fn state(&self) -> Option<PlayerState> {
        self.store.load().copied()
    }

    /// Loads, runs pure `step_offer`, then the same `apply_offer`: store,
    /// cross-cutting, domain only on accept. Domain delivers thin-player
    /// commands and timer intents.
    pub fn engage(&mut self, event: PlayerEvent) -> EngagementResult {
        let previous = self.store.load().copied().unwrap_or(self.initial);
        let outcome = step_offer(previous, event);
        let before = self.commands.len();
        let accepted = outcome.is_accepted();
        let reason = match &outcome {
            OfferOutcome::Refused { reason, .. } => Some(reason.clone()),
            OfferOutcome::Accepted { .. } => None,
        };
        let next = *outcome.next();
        let PlayerEngagement {
            store,
            commands,
            cross_cutting,
            timers,
            ..
        } = self;
        apply_offer(
            &outcome,
            cross_cutting,
            commands,
            |domain, commands| apply_domain_player(domain, commands, timers),
            |next| store.store(*next),
        );
        let delivered = if accepted {
            self.commands.items()[before..].to_vec()
        } else {
            Vec::new()
        };
        EngagementResult {
            session_id: self.session_id.clone(),
            accepted,
            reason,
            previous,
            next,
            delivered,
        }
    }

    pub fn fire_due_timeouts(&mut self) -> Vec<DueFireResult> {
        let due = self.timers.poll_due();
        let mut fired = Vec::new();
        for timeout in due {
            let event = player_event_from_timer_key(&timeout.event_key)
                .unwrap_or_else(|| panic!("unknown timer eventKey={}", timeout.event_key));
            let result = self.engage(event);
            fired.push(DueFireResult { event, result });
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::policy::TRACK_DURATION_MS;
    use super::*;
    use crate::effect::TimerIntent;

    #[test]
    fn pause_on_fresh_idle_is_refused_and_delivers_nothing() {
        let mut player = PlayerEngagement::new("fresh");
        let result = player.engage(PlayerEvent::Pause);
        assert!(!result.accepted);
        assert!(result.delivered.is_empty());
        assert!(player.commands.is_empty());
        assert_eq!(player.state(), Some(PlayerState::Idle));
        assert!(player.store.is_present());
        assert!(player.timers.pending().is_empty());
        assert_eq!(player.cross_cutting.metrics.get("player.refuse"), 1);
    }

    #[test]
    fn track_end_reenters_the_same_engagement() {
        let mut player = PlayerEngagement::new("demo");
        let played = player.engage(PlayerEvent::Play);
        assert!(played.accepted);
        assert_eq!(played.delivered, vec![ThinPlayerCommand::Play]);
        player.clock.advance(TRACK_DURATION_MS);
        let fired = player.fire_due_timeouts();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].event, PlayerEvent::TrackEnded);
        assert!(fired[0].result.accepted);
        assert_eq!(fired[0].result.delivered, vec![ThinPlayerCommand::Next]);
        assert_eq!(player.state(), Some(PlayerState::Playing));
        assert_eq!(
            player.commands.items(),
            &[ThinPlayerCommand::Play, ThinPlayerCommand::Next]
        );
    }

    #[test]
    fn two_engagements_do_not_share_store_player_or_timers() {
        let clock = VirtualClock::new();
        let mut a = PlayerEngagement::with_clock("a", clock.share());
        let mut b = PlayerEngagement::with_clock("b", clock.share());
        a.engage(PlayerEvent::Play);
        b.engage(PlayerEvent::Play);
        a.engage(PlayerEvent::Pause);
        assert_eq!(a.state(), Some(PlayerState::Paused));
        assert_eq!(b.state(), Some(PlayerState::Playing));
        assert!(a.timers.pending().is_empty());
        assert_eq!(b.timers.pending().len(), 1);
        assert_eq!(
            a.commands.items(),
            &[ThinPlayerCommand::Play, ThinPlayerCommand::Pause]
        );
        assert_eq!(b.commands.items(), &[ThinPlayerCommand::Play]);

        clock.advance(TRACK_DURATION_MS);
        let fired_a = a.fire_due_timeouts();
        assert!(fired_a.is_empty(), "paused session has no due track timer");
        let fired_b = b.fire_due_timeouts();
        assert_eq!(fired_b.len(), 1);
        assert!(fired_b[0].result.accepted);
        assert_eq!(a.commands.items().len(), 2);
        assert_eq!(
            b.commands.items(),
            &[ThinPlayerCommand::Play, ThinPlayerCommand::Next]
        );
    }

    #[test]
    fn unknown_timer_key_fails_hard() {
        let mut player = PlayerEngagement::new("x");
        player.timers.apply(&TimerIntent::Arm {
            id: "x".into(),
            delay_ms: 0,
            event_key: "NotAPlayerEvent".into(),
        });
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| player.fire_due_timeouts()));
        assert!(result.is_err());
    }
}
