//! Connection: hierarchy. Offline, and Online with Idle and Transferring.
//!
//! `connection_step` plans fragments. `Connection::handle` applies each fragment
//! (cross-cutting then domain) and only then assigns the leaf. Idle ↔ Transferring
//! does not exit Online, so the watchdog stays. Heartbeat does not re-arm.
//! Disconnect and WatchdogTimeout cancel the watchdog, then close the session.

use crate::bag::RecordingBag;
use crate::boundary::apply_fragments;
use crate::effect::{
    accept_transition_cross_cutting, audit_entry, audit_exit, metric_inc, refuse_cross_cutting,
    trace_span, CrossCuttingEnv, TimerIntent,
};
use crate::hierarchy::{
    dispatch_with_delegation, path_from_root, plan_transition, FragmentedStepEffects, HierarchyStep,
};
use crate::timer::{TimerPort, VirtualClock};

pub const CONNECTION_WATCHDOG_ID: &str = "connection.online.watchdog";
pub const CONNECTION_WATCHDOG_MS: u64 = 30_000;
const MACHINE: &str = "Connection";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnState {
    Offline,
    Online,
    Idle,
    Transferring,
}

impl ConnState {
    pub fn name(self) -> &'static str {
        match self {
            ConnState::Offline => "Offline",
            ConnState::Online => "Online",
            ConnState::Idle => "Idle",
            ConnState::Transferring => "Transferring",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnEvent {
    Connect,
    Disconnect,
    StartTransfer,
    FinishTransfer,
    Heartbeat,
    WatchdogTimeout,
}

impl ConnEvent {
    pub fn label(self) -> &'static str {
        match self {
            ConnEvent::Connect => "Connect",
            ConnEvent::Disconnect => "Disconnect",
            ConnEvent::StartTransfer => "StartTransfer",
            ConnEvent::FinishTransfer => "FinishTransfer",
            ConnEvent::Heartbeat => "Heartbeat",
            ConnEvent::WatchdogTimeout => "WatchdogTimeout",
        }
    }
}

pub fn conn_event_from_timer_key(event_key: &str) -> Option<ConnEvent> {
    if event_key == ConnEvent::WatchdogTimeout.label() {
        Some(ConnEvent::WatchdogTimeout)
    } else {
        None
    }
}

pub fn parent_of(state: &ConnState) -> Option<ConnState> {
    match state {
        ConnState::Idle | ConnState::Transferring => Some(ConnState::Online),
        ConnState::Offline | ConnState::Online => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionEffect {
    IncHeartbeat,
    OpenSession,
    CloseSession,
    Timer(TimerIntent),
}

impl ConnectionEffect {
    pub fn export_label(&self) -> String {
        match self {
            ConnectionEffect::IncHeartbeat => "IncHeartbeat".to_string(),
            ConnectionEffect::OpenSession => "OpenSession".to_string(),
            ConnectionEffect::CloseSession => "CloseSession".to_string(),
            ConnectionEffect::Timer(intent) => intent.export_label(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionOp {
    Opened,
    Closed,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandleResult {
    Handled {
        next: ConnState,
        domain: Vec<ConnectionEffect>,
    },
    Unhandled,
}

pub fn on_event(node: ConnState, event: ConnEvent, current_leaf: ConnState) -> HandleResult {
    match (node, event) {
        (ConnState::Offline, ConnEvent::Connect) => HandleResult::Handled {
            next: ConnState::Idle,
            domain: Vec::new(),
        },
        (ConnState::Online, ConnEvent::Disconnect | ConnEvent::WatchdogTimeout) => {
            HandleResult::Handled {
                next: ConnState::Offline,
                domain: Vec::new(),
            }
        }
        (ConnState::Online, ConnEvent::Heartbeat) => HandleResult::Handled {
            next: current_leaf,
            domain: vec![ConnectionEffect::IncHeartbeat],
        },
        (ConnState::Idle, ConnEvent::StartTransfer) => HandleResult::Handled {
            next: ConnState::Transferring,
            domain: Vec::new(),
        },
        (ConnState::Transferring, ConnEvent::FinishTransfer) => HandleResult::Handled {
            next: ConnState::Idle,
            domain: Vec::new(),
        },
        _ => HandleResult::Unhandled,
    }
}

pub fn enter_effects(state: ConnState) -> FragmentedStepEffects<ConnectionEffect> {
    match state {
        ConnState::Online => FragmentedStepEffects::of(
            vec![
                audit_entry(MACHINE, "Online", None),
                metric_inc("connection.session.open"),
                trace_span("connection.session", Some("open")),
            ],
            vec![
                ConnectionEffect::OpenSession,
                ConnectionEffect::Timer(TimerIntent::Arm {
                    id: CONNECTION_WATCHDOG_ID.to_string(),
                    delay_ms: CONNECTION_WATCHDOG_MS,
                    event_key: ConnEvent::WatchdogTimeout.label().to_string(),
                }),
            ],
        ),
        other => {
            FragmentedStepEffects::of(vec![audit_entry(MACHINE, other.name(), None)], Vec::new())
        }
    }
}

pub fn exit_effects(state: ConnState) -> FragmentedStepEffects<ConnectionEffect> {
    match state {
        ConnState::Online => FragmentedStepEffects::of(
            vec![
                audit_exit(MACHINE, "Online", None),
                metric_inc("connection.session.close"),
                trace_span("connection.session", Some("close")),
            ],
            vec![
                ConnectionEffect::Timer(TimerIntent::Cancel {
                    id: CONNECTION_WATCHDOG_ID.to_string(),
                }),
                ConnectionEffect::CloseSession,
            ],
        ),
        other => {
            FragmentedStepEffects::of(vec![audit_exit(MACHINE, other.name(), None)], Vec::new())
        }
    }
}

pub fn dispatch_connection(start: ConnState, event: ConnEvent) -> HandleResult {
    dispatch_with_delegation(
        start,
        &event,
        start,
        parent_of,
        |node, event, leaf| on_event(*node, *event, *leaf),
        |result| matches!(result, HandleResult::Unhandled),
        HandleResult::Unhandled,
    )
}

pub fn declared_effects(
    from: ConnState,
    event: ConnEvent,
    result: &HandleResult,
) -> FragmentedStepEffects<ConnectionEffect> {
    match result {
        HandleResult::Handled { next, domain } => {
            if *next != from {
                plan_transition(
                    &from,
                    next,
                    event.label(),
                    domain.clone(),
                    MACHINE,
                    |s| s.name().to_string(),
                    parent_of,
                    |s, _| enter_effects(*s),
                    |s, _| exit_effects(*s),
                    Vec::new(),
                )
            } else {
                let metric = if event == ConnEvent::Heartbeat {
                    metric_inc("connection.heartbeat")
                } else {
                    metric_inc("connection.same_leaf")
                };
                FragmentedStepEffects::of(
                    accept_transition_cross_cutting(
                        MACHINE,
                        from.name(),
                        event.label(),
                        next.name(),
                        vec![metric],
                    ),
                    domain.clone(),
                )
            }
        }
        HandleResult::Unhandled => FragmentedStepEffects::of(
            refuse_cross_cutting(
                MACHINE,
                from.name(),
                event.label(),
                "no state in hierarchy accepted event",
                "connection.refuse",
                "connection.refuse",
                event.label(),
            ),
            Vec::new(),
        ),
    }
}

pub fn connection_step(
    leaf: ConnState,
    event: ConnEvent,
) -> HierarchyStep<ConnState, ConnectionEffect> {
    let result = dispatch_connection(leaf, event);
    let effects = declared_effects(leaf, event, &result);
    match result {
        HandleResult::Handled { next, .. } => HierarchyStep::Handled { next, effects },
        HandleResult::Unhandled => HierarchyStep::Unhandled { effects },
    }
}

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
    use super::*;

    #[test]
    fn connect_fragment_order_pairs_online_entry_with_open_session() {
        let step = connection_step(ConnState::Offline, ConnEvent::Connect);
        let labels = step.effects().export_labels(ConnectionEffect::export_label);
        assert_eq!(
            labels,
            vec![
                "Audit.LogExit(Offline)",
                "Audit.LogTransition",
                "Metric.Inc(fsm.transitions)",
                "Audit.LogEntry(Online)",
                "Metric.Inc(connection.session.open)",
                "Trace.Span(connection.session,open)",
                "OpenSession",
                "Timer.Arm(connection.online.watchdog,30000ms,WatchdogTimeout)",
                "Audit.LogEntry(Idle)",
            ]
        );
    }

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
    fn watchdog_fire_ends_offline_and_unhandled_has_no_domain() {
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

        let refused = connection_step(ConnState::Offline, ConnEvent::Heartbeat);
        assert!(matches!(refused, HierarchyStep::Unhandled { .. }));
        let labels = refused
            .effects()
            .export_labels(ConnectionEffect::export_label);
        assert_eq!(
            labels,
            vec![
                "Audit.LogRefusal",
                "Metric.Inc(connection.refuse)",
                "Trace.Span(connection.refuse,Heartbeat)",
            ]
        );
        assert!(!conn.handle(ConnEvent::Disconnect));
        assert_eq!(conn.state, ConnState::Offline);
    }
}
