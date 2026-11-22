//! Machine: hierarchical, timers.
//!
//! Connection: hierarchy. Offline, and Online with Idle and Transferring.
//!
//! `connection_step` plans fragments. Idle ↔ Transferring does not exit Online,
//! so the watchdog arm stays. Heartbeat does not re-arm. Disconnect and
//! WatchdogTimeout cancel the watchdog, then close the session.

use crate::effect::{
    accept_transition_cross_cutting, audit_entry, audit_exit, metric_inc, refuse_cross_cutting,
    trace_span, TimerIntent,
};
use crate::hierarchy::{
    dispatch_with_delegation, plan_transition, FragmentedStepEffects, HierarchyStep, PlanTransition,
};

pub const CONNECTION_WATCHDOG_ID: &str = "connection.online.watchdog";
pub const CONNECTION_WATCHDOG_MS: u64 = 30_000;
const MACHINE: &str = "Connection";

/// Closed set of modes the step matches on; `name` is for logs and tables.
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

/// Closed alphabet for this machine.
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

pub fn parent_of(state: &ConnState) -> Option<ConnState> {
    match state {
        ConnState::Idle | ConnState::Transferring => Some(ConnState::Online),
        ConnState::Offline | ConnState::Online => None,
    }
}

/// Intents the boundary performs, with no cross-cutting variant; arm and cancel are a `TimerIntent` variant, not a third list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionEffect {
    IncHeartbeat,
    OpenSession,
    CloseSession,
    Timer(TimerIntent<ConnEvent>),
}

impl ConnectionEffect {
    pub fn export_label(&self) -> String {
        match self {
            ConnectionEffect::IncHeartbeat => "IncHeartbeat".to_string(),
            ConnectionEffect::OpenSession => "OpenSession".to_string(),
            ConnectionEffect::CloseSession => "CloseSession".to_string(),
            ConnectionEffect::Timer(intent) => {
                intent.export_label(|event| event.label().to_string())
            }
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
        (
            ConnState::Offline,
            ConnEvent::Disconnect
            | ConnEvent::StartTransfer
            | ConnEvent::FinishTransfer
            | ConnEvent::Heartbeat
            | ConnEvent::WatchdogTimeout,
        ) => HandleResult::Unhandled,
        (
            ConnState::Online,
            ConnEvent::Connect | ConnEvent::StartTransfer | ConnEvent::FinishTransfer,
        ) => HandleResult::Unhandled,
        // bubbles to Online
        (
            ConnState::Idle,
            ConnEvent::Connect
            | ConnEvent::Disconnect
            | ConnEvent::FinishTransfer
            | ConnEvent::Heartbeat
            | ConnEvent::WatchdogTimeout,
        ) => HandleResult::Unhandled,
        // bubbles to Online
        (
            ConnState::Transferring,
            ConnEvent::Connect
            | ConnEvent::Disconnect
            | ConnEvent::StartTransfer
            | ConnEvent::Heartbeat
            | ConnEvent::WatchdogTimeout,
        ) => HandleResult::Unhandled,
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
                    event: ConnEvent::WatchdogTimeout,
                }),
            ],
        ),
        ConnState::Offline | ConnState::Idle | ConnState::Transferring => {
            FragmentedStepEffects::of(vec![audit_entry(MACHINE, state.name(), None)], Vec::new())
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
        ConnState::Offline | ConnState::Idle | ConnState::Transferring => {
            FragmentedStepEffects::of(vec![audit_exit(MACHINE, state.name(), None)], Vec::new())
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
    result: HandleResult,
) -> HierarchyStep<ConnState, ConnectionEffect> {
    match result {
        HandleResult::Handled { next, domain } => {
            let effects = if next != from {
                plan_transition(
                    PlanTransition {
                        from: &from,
                        to: &next,
                        event_label: event.label(),
                        handler_domain: domain,
                        machine_name: MACHINE,
                        transition_extras: Vec::new(),
                    },
                    |s| s.name().to_string(),
                    parent_of,
                    |s, _| enter_effects(*s),
                    |s, _| exit_effects(*s),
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
                    domain,
                )
            };
            HierarchyStep::Handled { next, effects }
        }
        HandleResult::Unhandled => HierarchyStep::Unhandled {
            effects: FragmentedStepEffects::of(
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
        },
    }
}

/// Returns fragments. The caller applies them and only then assigns the leaf.
/// Idle ↔ Transferring does not exit Online, so the watchdog arm stays.
pub fn connection_step(
    leaf: ConnState,
    event: ConnEvent,
) -> HierarchyStep<ConnState, ConnectionEffect> {
    declared_effects(leaf, event, dispatch_connection(leaf, event))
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
    fn unhandled_heartbeat_has_no_domain() {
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
    }
}
