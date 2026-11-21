//! Live connection. `handle` applies each fragment (cross-cutting then domain)
//! and only then assigns the leaf.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::apply_fragments;
use crate::effect::CrossCuttingEnv;
use crate::hierarchy::{path_from_root, FragmentedStepEffects, HierarchyStep};
use crate::timer::{TimerPort, VirtualClock};

use policy::{
    conn_event_from_timer_key, connection_step, enter_effects, parent_of, ConnEvent, ConnState,
    ConnectionEffect,
};

/// The recorded write delivered on accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOp {
    Opened,
    Closed,
}

/// Where intents become writes; a second device is a second field, not a port trait.
pub struct ConnectionPort {
    pub sessions: RecordingBag<SessionOp>,
    heartbeats: u32,
}

impl ConnectionPort {
    pub fn new() -> Self {
        Self {
            sessions: RecordingBag::new(),
            heartbeats: 0,
        }
    }

    pub fn heartbeats(&self) -> u32 {
        self.heartbeats
    }

    pub fn inc_heartbeat(&mut self) {
        self.heartbeats += 1;
    }
}

impl Default for ConnectionPort {
    fn default() -> Self {
        Self::new()
    }
}

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_connection(
    domain: &[ConnectionEffect],
    port: &mut ConnectionPort,
    timers: &mut TimerPort,
) {
    for effect in domain {
        match effect {
            ConnectionEffect::IncHeartbeat => port.inc_heartbeat(),
            ConnectionEffect::OpenSession => port.sessions.record(SessionOp::Opened),
            ConnectionEffect::CloseSession => port.sessions.record(SessionOp::Closed),
            ConnectionEffect::Timer(intent) => timers.apply(intent),
        }
    }
}

/// Owns the current mode, `CrossCuttingEnv`, and the ports; the transition match stays in `policy`.
pub struct Connection {
    pub state: ConnState,
    pub cross_cutting: CrossCuttingEnv,
    pub port: ConnectionPort,
    pub clock: VirtualClock,
    pub timers: TimerPort,
}

impl Connection {
    pub fn new() -> Self {
        Self::with_initial(ConnState::Offline)
    }

    pub fn with_initial(initial: ConnState) -> Self {
        let clock = VirtualClock::new();
        let timers = TimerPort::new(clock.share());
        let mut machine = Self {
            state: initial,
            cross_cutting: CrossCuttingEnv::new(),
            port: ConnectionPort::new(),
            clock,
            timers,
        };
        let effects = path_from_root(initial, parent_of)
            .into_iter()
            .fold(FragmentedStepEffects::empty(), |acc, state| {
                acc.and(enter_effects(state))
            });
        machine.apply_effects(&effects);
        machine
    }

    /// `apply_fragments`: each fragment's cross-cutting, then that fragment's domain.
    /// Then assigns the leaf. Do not use `apply_accepted` here.
    pub fn handle(&mut self, event: ConnEvent) -> bool {
        let from = self.state;
        let step = connection_step(from, event);
        self.apply_effects(step.effects());
        match step {
            HierarchyStep::Handled { next, .. } => {
                if next != from {
                    self.state = next;
                }
                true
            }
            HierarchyStep::Unhandled { .. } => false,
        }
    }

    pub fn fire_due_timeouts(&mut self) -> Vec<ConnEvent> {
        let due = self.timers.poll_due();
        let mut fired = Vec::new();
        for timeout in due {
            let event = conn_event_from_timer_key(&timeout.event_key)
                .unwrap_or_else(|| panic!("unknown timer eventKey={}", timeout.event_key));
            self.handle(event);
            fired.push(event);
        }
        fired
    }

    fn apply_effects(&mut self, effects: &FragmentedStepEffects<ConnectionEffect>) {
        let Connection {
            cross_cutting,
            port,
            timers,
            ..
        } = self;
        apply_fragments(effects, cross_cutting, port, |domain, port| {
            apply_domain_connection(domain, port, timers);
        });
    }
}

impl Default for Connection {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::policy::CONNECTION_WATCHDOG_MS;
    use super::*;

    #[test]
    fn watchdog_stays_across_idle_and_transferring_and_heartbeat_does_not_rearm() {
        let mut conn = Connection::new();
        assert!(conn.timers.pending().is_empty());
        assert!(conn.handle(ConnEvent::Connect));
        assert_eq!(conn.state, ConnState::Idle);
        let due = conn.timers.pending()[0].due_at_ms;
        assert_eq!(conn.port.sessions.items(), &[SessionOp::Opened]);
        conn.handle(ConnEvent::Heartbeat);
        assert_eq!(conn.port.heartbeats(), 1);
        assert_eq!(conn.timers.pending()[0].due_at_ms, due);
        conn.handle(ConnEvent::StartTransfer);
        assert_eq!(conn.state, ConnState::Transferring);
        assert_eq!(conn.timers.pending()[0].due_at_ms, due);
        conn.handle(ConnEvent::FinishTransfer);
        assert_eq!(conn.state, ConnState::Idle);
        assert_eq!(conn.timers.pending()[0].due_at_ms, due);
        assert_eq!(conn.port.sessions.items(), &[SessionOp::Opened]);
    }

    #[test]
    fn watchdog_fire_ends_offline_and_disconnect_stays_offline() {
        let mut conn = Connection::new();
        conn.handle(ConnEvent::Connect);
        conn.clock.advance(CONNECTION_WATCHDOG_MS);
        let fired = conn.fire_due_timeouts();
        assert_eq!(fired, vec![ConnEvent::WatchdogTimeout]);
        assert_eq!(conn.state, ConnState::Offline);
        assert!(conn.timers.pending().is_empty());
        assert_eq!(
            conn.port.sessions.items(),
            &[SessionOp::Opened, SessionOp::Closed]
        );
        assert!(!conn.handle(ConnEvent::Disconnect));
        assert_eq!(conn.state, ConnState::Offline);
    }
}
