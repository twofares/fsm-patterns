//! Machine: outcome shapes for flat (total), CSP / partial, and timers.
//!
//! Pure outcome shapes and the cross-cutting vocabulary.
//!
//! A pure step returns data. It does not touch ports, clocks, or this module's
//! interpreter. Cross-cutting (audit, metric, trace) is one list. Domain intents
//! are a second list, vignette-local. Timers are domain `TimerIntent`s, not a
//! third list on the outcome.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::log::{RecordKind, TransitionLog};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audit {
    LogTransition {
        machine: String,
        from: String,
        event: String,
        to: String,
    },
    LogEntry {
        machine: String,
        state: String,
        detail: Option<String>,
    },
    LogExit {
        machine: String,
        state: String,
        detail: Option<String>,
    },
    LogRefusal {
        machine: String,
        state: String,
        event: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Metric {
    Inc { name: String, delta: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trace {
    Span {
        name: String,
        detail: Option<String>,
    },
}

/// One cross-cutting list. The boundary routes each family to its own sink.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrossCuttingEffect {
    Audit(Audit),
    Metric(Metric),
    Trace(Trace),
}

impl CrossCuttingEffect {
    pub fn export_label(&self) -> String {
        match self {
            CrossCuttingEffect::Audit(Audit::LogTransition { .. }) => {
                "Audit.LogTransition".to_string()
            }
            CrossCuttingEffect::Audit(Audit::LogEntry { state, .. }) => {
                format!("Audit.LogEntry({state})")
            }
            CrossCuttingEffect::Audit(Audit::LogExit { state, .. }) => {
                format!("Audit.LogExit({state})")
            }
            CrossCuttingEffect::Audit(Audit::LogRefusal { .. }) => "Audit.LogRefusal".to_string(),
            CrossCuttingEffect::Metric(Metric::Inc { name, delta }) => {
                if *delta == 1 {
                    format!("Metric.Inc({name})")
                } else {
                    format!("Metric.Inc({name},{delta})")
                }
            }
            CrossCuttingEffect::Trace(Trace::Span { name, detail }) => match detail {
                None => format!("Trace.Span({name})"),
                Some(detail) => format!("Trace.Span({name},{detail})"),
            },
        }
    }
}

pub fn audit_transition(machine: &str, from: &str, event: &str, to: &str) -> CrossCuttingEffect {
    CrossCuttingEffect::Audit(Audit::LogTransition {
        machine: machine.to_string(),
        from: from.to_string(),
        event: event.to_string(),
        to: to.to_string(),
    })
}

pub fn audit_entry(machine: &str, state: &str, detail: Option<&str>) -> CrossCuttingEffect {
    CrossCuttingEffect::Audit(Audit::LogEntry {
        machine: machine.to_string(),
        state: state.to_string(),
        detail: detail.map(str::to_string),
    })
}

pub fn audit_exit(machine: &str, state: &str, detail: Option<&str>) -> CrossCuttingEffect {
    CrossCuttingEffect::Audit(Audit::LogExit {
        machine: machine.to_string(),
        state: state.to_string(),
        detail: detail.map(str::to_string),
    })
}

pub fn audit_refusal(machine: &str, state: &str, event: &str, reason: &str) -> CrossCuttingEffect {
    CrossCuttingEffect::Audit(Audit::LogRefusal {
        machine: machine.to_string(),
        state: state.to_string(),
        event: event.to_string(),
        reason: reason.to_string(),
    })
}

pub fn metric_inc(name: &str) -> CrossCuttingEffect {
    metric_inc_by(name, 1)
}

pub fn metric_inc_by(name: &str, delta: i32) -> CrossCuttingEffect {
    CrossCuttingEffect::Metric(Metric::Inc {
        name: name.to_string(),
        delta,
    })
}

pub fn trace_span(name: &str, detail: Option<&str>) -> CrossCuttingEffect {
    CrossCuttingEffect::Trace(Trace::Span {
        name: name.to_string(),
        detail: detail.map(str::to_string),
    })
}

/// Accept preamble: transition audit, `fsm.transitions`, then machine extras.
pub fn accept_transition_cross_cutting(
    machine: &str,
    from: &str,
    event: &str,
    to: &str,
    extras: Vec<CrossCuttingEffect>,
) -> Vec<CrossCuttingEffect> {
    let mut effects = vec![
        audit_transition(machine, from, event, to),
        metric_inc("fsm.transitions"),
    ];
    effects.extend(extras);
    effects
}

/// Refuse package: audit, named metric, trace. Callers pass trace detail on purpose.
/// Connection uses the event label; file and door use the reason text.
pub fn refuse_cross_cutting(
    machine: &str,
    state: &str,
    event: &str,
    reason: &str,
    metric_name: &str,
    trace_name: &str,
    trace_detail: &str,
) -> Vec<CrossCuttingEffect> {
    vec![
        audit_refusal(machine, state, event, reason),
        metric_inc(metric_name),
        trace_span(trace_name, Some(trace_detail)),
    ]
}

/// Total step. Always has a successor and both lists. Domain may be empty; that
/// is not a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepResult<S, D> {
    pub next: S,
    pub cross_cutting: Vec<CrossCuttingEffect>,
    pub domain: Vec<D>,
}

impl<S, D> StepResult<S, D> {
    pub fn export_labels(&self, domain_label: impl Fn(&D) -> String) -> Vec<String> {
        let mut labels: Vec<String> = self
            .cross_cutting
            .iter()
            .map(CrossCuttingEffect::export_label)
            .collect();
        labels.extend(self.domain.iter().map(domain_label));
        labels
    }
}

/// Partial step. `Refused` has no domain field, so a decline cannot carry I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfferOutcome<S, D> {
    Accepted {
        next: S,
        cross_cutting: Vec<CrossCuttingEffect>,
        domain: Vec<D>,
    },
    Refused {
        reason: String,
        next: S,
        cross_cutting: Vec<CrossCuttingEffect>,
    },
}

impl<S, D> OfferOutcome<S, D> {
    pub fn next(&self) -> &S {
        match self {
            OfferOutcome::Accepted { next, .. } | OfferOutcome::Refused { next, .. } => next,
        }
    }

    pub fn cross_cutting(&self) -> &[CrossCuttingEffect] {
        match self {
            OfferOutcome::Accepted { cross_cutting, .. }
            | OfferOutcome::Refused { cross_cutting, .. } => cross_cutting,
        }
    }

    pub fn is_accepted(&self) -> bool {
        matches!(self, OfferOutcome::Accepted { .. })
    }

    pub fn export_labels(&self, domain_label: impl Fn(&D) -> String) -> Vec<String> {
        let mut labels: Vec<String> = self
            .cross_cutting()
            .iter()
            .map(CrossCuttingEffect::export_label)
            .collect();
        if let OfferOutcome::Accepted { domain, .. } = self {
            labels.extend(domain.iter().map(domain_label));
        }
        labels
    }
}

/// Delayed-send intent. It lives in a domain list. Pure steps never read a clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimerIntent<E> {
    Arm { id: String, delay_ms: u64, event: E },
    Cancel { id: String },
}

impl<E> TimerIntent<E> {
    pub fn export_label(&self, event_label: impl Fn(&E) -> String) -> String {
        match self {
            TimerIntent::Arm {
                id,
                delay_ms,
                event,
            } => format!("Timer.Arm({id},{delay_ms}ms,{})", event_label(event)),
            TimerIntent::Cancel { id } => format!("Timer.Cancel({id})"),
        }
    }
}

/// Counter bag. `share` is another handle to the same counters (like the Kotlin port object).
#[derive(Debug, Clone)]
pub struct MetricsPort {
    counts: Rc<RefCell<BTreeMap<String, i32>>>,
}

impl Default for MetricsPort {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsPort {
    pub fn new() -> Self {
        Self {
            counts: Rc::new(RefCell::new(BTreeMap::new())),
        }
    }

    pub fn share(&self) -> Self {
        self.clone()
    }

    pub fn inc(&mut self, name: &str, delta: i32) {
        let mut counts = self.counts.borrow_mut();
        *counts.entry(name.to_string()).or_insert(0) += delta;
    }

    pub fn get(&self, name: &str) -> i32 {
        self.counts.borrow().get(name).copied().unwrap_or(0)
    }

    pub fn snapshot(&self) -> Vec<(String, i32)> {
        self.counts
            .borrow()
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    pub fn clear(&mut self) {
        self.counts.borrow_mut().clear();
    }

    pub fn snapshot_text(&self) -> String {
        let counts = self.counts.borrow();
        let body = counts
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{{body}}}")
    }
}

#[derive(Debug, Default)]
pub struct TracePort {
    spans: Vec<String>,
}

impl TracePort {
    pub fn new() -> Self {
        Self { spans: Vec::new() }
    }

    pub fn note(&mut self, name: &str, detail: Option<&str>) {
        match detail {
            None => self.spans.push(name.to_string()),
            Some(detail) => self.spans.push(format!("{name}:{detail}")),
        }
    }

    pub fn spans(&self) -> &[String] {
        &self.spans
    }

    pub fn clear(&mut self) {
        self.spans.clear();
    }

    pub fn snapshot_text(&self) -> String {
        format!("[{}]", self.spans.join(", "))
    }
}

/// Process-wide observability sinks. Domain ports stay on the vignette.
#[derive(Debug, Default)]
pub struct CrossCuttingEnv {
    pub log: TransitionLog,
    pub metrics: MetricsPort,
    pub traces: TracePort,
}

impl CrossCuttingEnv {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> String {
        format!(
            "metrics={}; traces={}",
            self.metrics.snapshot_text(),
            self.traces.snapshot_text()
        )
    }
}

/// Boundary-only. Pure steps do not call this.
pub fn apply_cross_cutting(effects: &[CrossCuttingEffect], env: &mut CrossCuttingEnv) {
    for effect in effects {
        apply_one_cross_cutting(effect, env);
    }
}

pub fn apply_one_cross_cutting(effect: &CrossCuttingEffect, env: &mut CrossCuttingEnv) {
    match effect {
        CrossCuttingEffect::Audit(Audit::LogTransition {
            machine,
            from,
            event,
            to,
        }) => env.log.record_transition(machine, from, event, to),
        CrossCuttingEffect::Audit(Audit::LogEntry {
            machine,
            state,
            detail,
        }) => env.log.record_entry(machine, state, detail.as_deref()),
        CrossCuttingEffect::Audit(Audit::LogExit {
            machine,
            state,
            detail,
        }) => env.log.record_exit(machine, state, detail.as_deref()),
        CrossCuttingEffect::Audit(Audit::LogRefusal {
            machine,
            state,
            event,
            reason,
        }) => env.log.record_refusal(machine, state, event, reason),
        CrossCuttingEffect::Metric(Metric::Inc { name, delta }) => env.metrics.inc(name, *delta),
        CrossCuttingEffect::Trace(Trace::Span { name, detail }) => {
            env.traces.note(name, detail.as_deref())
        }
    }
}

pub fn count_kind(env: &CrossCuttingEnv, kind: RecordKind) -> usize {
    env.log.snapshot().iter().filter(|r| r.kind == kind).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_labels_keep_family_text() {
        assert_eq!(
            metric_inc("fsm.transitions").export_label(),
            "Metric.Inc(fsm.transitions)"
        );
        assert_eq!(metric_inc_by("x", 3).export_label(), "Metric.Inc(x,3)");
        assert_eq!(
            trace_span("light.emergency", Some("emergency interrupt → Flash")).export_label(),
            "Trace.Span(light.emergency,emergency interrupt → Flash)"
        );
        assert_eq!(
            TimerIntent::Arm {
                id: "light.dwell".into(),
                delay_ms: 5000,
                event: "DwellElapsed",
            }
            .export_label(|event| (*event).to_string()),
            "Timer.Arm(light.dwell,5000ms,DwellElapsed)"
        );
        assert_eq!(
            TimerIntent::Cancel::<&str> {
                id: "light.dwell".into(),
            }
            .export_label(|event| (*event).to_string()),
            "Timer.Cancel(light.dwell)"
        );
    }

    #[test]
    fn accept_bundle_puts_extras_after_the_preamble() {
        let list = accept_transition_cross_cutting(
            "TrafficLight",
            "Red",
            "Tick",
            "Green",
            vec![metric_inc("light.ticks")],
        );
        let labels: Vec<_> = list.iter().map(CrossCuttingEffect::export_label).collect();
        assert_eq!(
            labels,
            vec![
                "Audit.LogTransition",
                "Metric.Inc(fsm.transitions)",
                "Metric.Inc(light.ticks)",
            ]
        );
    }

    #[test]
    fn refuse_bundle_uses_the_caller_trace_detail() {
        let list = refuse_cross_cutting(
            "Connection",
            "Offline",
            "Heartbeat",
            "no state in hierarchy accepted event",
            "connection.refuse",
            "connection.refuse",
            "Heartbeat",
        );
        let labels: Vec<_> = list.iter().map(CrossCuttingEffect::export_label).collect();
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
