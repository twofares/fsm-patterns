//! Machine: hiding and internal events over a two-party rendezvous.
//!
//! Ingress and router synchronize on RouteLeft and RouteRight. Those names are
//! concealed: the caller cannot offer them, and a visible accept does not stay
//! in the pre-hidden state. Both post-hidden continuations are returned.
//! `DispatchStep::Refused` has no domain field.

use crate::effect::{
    accept_transition_cross_cutting, metric_inc, refuse_cross_cutting, Audit, CrossCuttingEffect,
};

/// Ingress starts here. The router starts at [`RouterState::Idle`].
pub const INITIAL_INGRESS: IngressState = IngressState::Idle;

/// Router starts here. Ingress starts at [`IngressState::Idle`].
pub const INITIAL_ROUTER: RouterState = RouterState::Idle;

/// Closed set of ingress modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngressState {
    Idle,
    Pending,
    WaitLeft,
    WaitRight,
}

impl IngressState {
    pub fn label(self) -> &'static str {
        match self {
            IngressState::Idle => "Idle",
            IngressState::Pending => "Pending",
            IngressState::WaitLeft => "WaitLeft",
            IngressState::WaitRight => "WaitRight",
        }
    }
}

/// Closed set of router modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterState {
    Idle,
    SentLeft,
    SentRight,
}

impl RouterState {
    pub fn label(self) -> &'static str {
        match self {
            RouterState::Idle => "Idle",
            RouterState::SentLeft => "SentLeft",
            RouterState::SentRight => "SentRight",
        }
    }
}

/// Union of the two alphabets. RouteLeft and RouteRight are concealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchEvent {
    Submit,
    RouteLeft,
    RouteRight,
    AckLeft,
    AckRight,
}

impl DispatchEvent {
    pub fn label(self) -> &'static str {
        match self {
            DispatchEvent::Submit => "Submit",
            DispatchEvent::RouteLeft => "RouteLeft",
            DispatchEvent::RouteRight => "RouteRight",
            DispatchEvent::AckLeft => "AckLeft",
            DispatchEvent::AckRight => "AckRight",
        }
    }
}

/// Intents the boundary performs, with no cross-cutting variant.
/// Ingress intents are declared before router intents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchEffect {
    AcceptJob,
    MarkLeft,
    MarkRight,
    ConfirmLeft,
    ConfirmRight,
    DispatchLeft,
    DispatchRight,
    ClearLeft,
    ClearRight,
}

impl DispatchEffect {
    pub fn label(self) -> &'static str {
        match self {
            DispatchEffect::AcceptJob => "AcceptJob",
            DispatchEffect::MarkLeft => "MarkLeft",
            DispatchEffect::MarkRight => "MarkRight",
            DispatchEffect::ConfirmLeft => "ConfirmLeft",
            DispatchEffect::ConfirmRight => "ConfirmRight",
            DispatchEffect::DispatchLeft => "DispatchLeft",
            DispatchEffect::DispatchRight => "DispatchRight",
            DispatchEffect::ClearLeft => "ClearLeft",
            DispatchEffect::ClearRight => "ClearRight",
        }
    }

    pub fn export_label(self) -> String {
        self.label().to_string()
    }
}

/// Which alphabets contained the event on a parallel accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Participation {
    Shared,
    IngressOnly,
    RouterOnly,
}

/// One possible state after a concealed step. Branch I/O stays on this value
/// until a later visible offer selects the continuation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continuation {
    pub ingress: IngressState,
    pub router: RouterState,
    pub concealed_domain: Vec<DispatchEffect>,
    pub external_menu: Vec<DispatchEvent>,
}

/// External pure result. `Refused` has no domain field.
/// `Accepted` lists every post-hidden continuation and does not pick one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchStep {
    Accepted {
        participation: Participation,
        cross_cutting: Vec<CrossCuttingEffect>,
        external_domain: Vec<DispatchEffect>,
        continuations: Vec<Continuation>,
    },
    Refused {
        reason: String,
        cross_cutting: Vec<CrossCuttingEffect>,
    },
}

impl DispatchStep {
    /// Event names on external transition audits. Concealed names are not among them.
    pub fn external_transition_events(&self) -> Vec<String> {
        let cross_cutting = match self {
            DispatchStep::Accepted { cross_cutting, .. }
            | DispatchStep::Refused { cross_cutting, .. } => cross_cutting,
        };
        cross_cutting
            .iter()
            .filter_map(|effect| match effect {
                CrossCuttingEffect::Audit(Audit::LogTransition { event, .. }) => {
                    Some(event.clone())
                }
                _ => None,
            })
            .collect()
    }
}

pub fn ingress_alphabet() -> &'static [DispatchEvent] {
    &[
        DispatchEvent::Submit,
        DispatchEvent::RouteLeft,
        DispatchEvent::RouteRight,
        DispatchEvent::AckLeft,
        DispatchEvent::AckRight,
    ]
}

pub fn router_alphabet() -> &'static [DispatchEvent] {
    &[
        DispatchEvent::RouteLeft,
        DispatchEvent::RouteRight,
        DispatchEvent::AckLeft,
        DispatchEvent::AckRight,
    ]
}

pub fn concealed_events() -> &'static [DispatchEvent] {
    &[DispatchEvent::RouteLeft, DispatchEvent::RouteRight]
}

pub fn is_concealed(event: DispatchEvent) -> bool {
    concealed_events().contains(&event)
}

pub fn configuration_label(ingress: IngressState, router: RouterState) -> String {
    format!("ingress={}, router={}", ingress.label(), router.label())
}

pub fn external_refusal(
    state_label: &str,
    event: DispatchEvent,
    reason: &str,
) -> Vec<CrossCuttingEffect> {
    refuse_cross_cutting(
        "Dispatch",
        state_label,
        event.label(),
        reason,
        "dispatch.refuse",
        "dispatch.refuse",
        reason,
    )
}

/// Events the environment can offer in this configuration.
pub fn external_menu(ingress: IngressState, router: RouterState) -> Vec<DispatchEvent> {
    ingress_alphabet()
        .iter()
        .copied()
        .filter(|event| !is_concealed(*event) && parallel_accepts(ingress, router, *event))
        .collect()
}

/// Alphabetised parallel step with the concealed names still visible.
/// Offering RouteLeft here selects that branch. [`external_step`] will not.
pub fn parallel_step(
    ingress: IngressState,
    router: RouterState,
    event: DispatchEvent,
) -> ParallelStep {
    let ingress_in = ingress_alphabet().contains(&event);
    let router_in = router_alphabet().contains(&event);
    let ingress_move = if ingress_in {
        ingress_offer(ingress, event)
    } else {
        None
    };
    let router_move = if router_in {
        router_offer(router, event)
    } else {
        None
    };
    match (ingress_in, router_in) {
        (true, true) => match (ingress_move, router_move) {
            (Some((next_ingress, ingress_domain)), Some((next_router, router_domain))) => {
                ParallelStep::Accepted {
                    participation: Participation::Shared,
                    ingress: next_ingress,
                    router: next_router,
                    cross_cutting: accept_cc(ingress, router, next_ingress, next_router, event),
                    domain: join_domain(ingress_domain, router_domain),
                }
            }
            (ingress_hit, router_hit) => ParallelStep::Refused {
                reason: format!(
                    "shared event {} refused; {}",
                    event.label(),
                    missing(ingress_hit.is_some(), router_hit.is_some())
                ),
            },
        },
        (true, false) => match ingress_move {
            Some((next_ingress, ingress_domain)) => ParallelStep::Accepted {
                participation: Participation::IngressOnly,
                ingress: next_ingress,
                router,
                cross_cutting: accept_cc(ingress, router, next_ingress, router, event),
                domain: ingress_domain,
            },
            None => ParallelStep::Refused {
                reason: format!(
                    "private event {} refused; ingress does not offer it",
                    event.label()
                ),
            },
        },
        (false, true) => match router_move {
            Some((next_router, router_domain)) => ParallelStep::Accepted {
                participation: Participation::RouterOnly,
                ingress,
                router: next_router,
                cross_cutting: accept_cc(ingress, router, ingress, next_router, event),
                domain: router_domain,
            },
            None => ParallelStep::Refused {
                reason: format!(
                    "private event {} refused; router does not offer it",
                    event.label()
                ),
            },
        },
        (false, false) => ParallelStep::Refused {
            reason: format!("event {} is in neither alphabet; refused", event.label()),
        },
    }
}

/// One unhidden parallel result. `Refused` has no domain field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParallelStep {
    Accepted {
        participation: Participation,
        ingress: IngressState,
        router: RouterState,
        cross_cutting: Vec<CrossCuttingEffect>,
        domain: Vec<DispatchEffect>,
    },
    Refused {
        reason: String,
    },
}

/// External offer. Concealed names are refused even when [`parallel_step`] would accept them.
/// A visible accept then takes one concealed step and returns every continuation.
pub fn external_step(
    ingress: IngressState,
    router: RouterState,
    event: DispatchEvent,
) -> DispatchStep {
    if is_concealed(event) {
        let reason = "concealed event is not an external transition";
        return DispatchStep::Refused {
            cross_cutting: external_refusal(&configuration_label(ingress, router), event, reason),
            reason: reason.to_string(),
        };
    }
    match parallel_step(ingress, router, event) {
        ParallelStep::Refused { reason } => DispatchStep::Refused {
            cross_cutting: external_refusal(&configuration_label(ingress, router), event, &reason),
            reason,
        },
        ParallelStep::Accepted {
            participation,
            ingress: next_ingress,
            router: next_router,
            cross_cutting,
            domain,
        } => DispatchStep::Accepted {
            participation,
            cross_cutting,
            external_domain: domain,
            continuations: concealed_successors(next_ingress, next_router),
        },
    }
}

fn parallel_accepts(ingress: IngressState, router: RouterState, event: DispatchEvent) -> bool {
    matches!(
        parallel_step(ingress, router, event),
        ParallelStep::Accepted { .. }
    )
}

/// One automatic hidden step, every way it can go. No hidden offer leaves the pre-hidden state.
fn concealed_successors(ingress: IngressState, router: RouterState) -> Vec<Continuation> {
    let mut successors = Vec::new();
    for event in concealed_events() {
        if let ParallelStep::Accepted {
            ingress: next_ingress,
            router: next_router,
            domain,
            ..
        } = parallel_step(ingress, router, *event)
        {
            successors.push(Continuation {
                ingress: next_ingress,
                router: next_router,
                concealed_domain: domain,
                external_menu: external_menu(next_ingress, next_router),
            });
        }
    }
    if successors.is_empty() {
        successors.push(Continuation {
            ingress,
            router,
            concealed_domain: Vec::new(),
            external_menu: external_menu(ingress, router),
        });
    }
    successors
}

fn ingress_offer(
    state: IngressState,
    event: DispatchEvent,
) -> Option<(IngressState, Vec<DispatchEffect>)> {
    match (state, event) {
        (IngressState::Idle, DispatchEvent::Submit) => {
            Some((IngressState::Pending, vec![DispatchEffect::AcceptJob]))
        }
        (IngressState::Pending, DispatchEvent::RouteLeft) => {
            Some((IngressState::WaitLeft, vec![DispatchEffect::MarkLeft]))
        }
        (IngressState::Pending, DispatchEvent::RouteRight) => {
            Some((IngressState::WaitRight, vec![DispatchEffect::MarkRight]))
        }
        (IngressState::WaitLeft, DispatchEvent::AckLeft) => {
            Some((IngressState::Idle, vec![DispatchEffect::ConfirmLeft]))
        }
        (IngressState::WaitRight, DispatchEvent::AckRight) => {
            Some((IngressState::Idle, vec![DispatchEffect::ConfirmRight]))
        }
        (
            IngressState::Idle,
            DispatchEvent::RouteLeft
            | DispatchEvent::RouteRight
            | DispatchEvent::AckLeft
            | DispatchEvent::AckRight,
        ) => None,
        (
            IngressState::Pending,
            DispatchEvent::Submit | DispatchEvent::AckLeft | DispatchEvent::AckRight,
        ) => None,
        (
            IngressState::WaitLeft,
            DispatchEvent::Submit
            | DispatchEvent::RouteLeft
            | DispatchEvent::RouteRight
            | DispatchEvent::AckRight,
        ) => None,
        (
            IngressState::WaitRight,
            DispatchEvent::Submit
            | DispatchEvent::RouteLeft
            | DispatchEvent::RouteRight
            | DispatchEvent::AckLeft,
        ) => None,
    }
}

fn router_offer(
    state: RouterState,
    event: DispatchEvent,
) -> Option<(RouterState, Vec<DispatchEffect>)> {
    match (state, event) {
        (RouterState::Idle, DispatchEvent::RouteLeft) => {
            Some((RouterState::SentLeft, vec![DispatchEffect::DispatchLeft]))
        }
        (RouterState::Idle, DispatchEvent::RouteRight) => {
            Some((RouterState::SentRight, vec![DispatchEffect::DispatchRight]))
        }
        (RouterState::SentLeft, DispatchEvent::AckLeft) => {
            Some((RouterState::Idle, vec![DispatchEffect::ClearLeft]))
        }
        (RouterState::SentRight, DispatchEvent::AckRight) => {
            Some((RouterState::Idle, vec![DispatchEffect::ClearRight]))
        }
        (
            RouterState::Idle,
            DispatchEvent::Submit | DispatchEvent::AckLeft | DispatchEvent::AckRight,
        ) => None,
        (
            RouterState::SentLeft,
            DispatchEvent::Submit
            | DispatchEvent::RouteLeft
            | DispatchEvent::RouteRight
            | DispatchEvent::AckRight,
        ) => None,
        (
            RouterState::SentRight,
            DispatchEvent::Submit
            | DispatchEvent::RouteLeft
            | DispatchEvent::RouteRight
            | DispatchEvent::AckLeft,
        ) => None,
    }
}

fn join_domain(
    ingress_domain: Vec<DispatchEffect>,
    router_domain: Vec<DispatchEffect>,
) -> Vec<DispatchEffect> {
    ingress_domain.into_iter().chain(router_domain).collect()
}

fn missing(ingress_offers: bool, router_offers: bool) -> &'static str {
    match (ingress_offers, router_offers) {
        (false, false) => "ingress and router do not offer it",
        (false, true) => "ingress does not offer it",
        (true, false) => "router does not offer it",
        (true, true) => "a participant does not offer it",
    }
}

fn accept_cc(
    from_ingress: IngressState,
    from_router: RouterState,
    ingress: IngressState,
    router: RouterState,
    event: DispatchEvent,
) -> Vec<CrossCuttingEffect> {
    accept_transition_cross_cutting(
        "Dispatch",
        &configuration_label(from_ingress, from_router),
        event.label(),
        &configuration_label(ingress, router),
        vec![metric_inc("dispatch.accept")],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offering_a_hidden_name_from_idle_is_not_an_external_transition() {
        let step = external_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::RouteLeft);
        assert!(step.external_transition_events().is_empty());
        match step {
            DispatchStep::Refused { reason, .. } => {
                assert_eq!(reason, "concealed event is not an external transition");
            }
            DispatchStep::Accepted { .. } => panic!("RouteLeft must not be an external transition"),
        }
    }

    #[test]
    fn hidden_offer_does_not_select_the_branch_the_network_would_synchronize() {
        let pre = parallel_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::Submit);
        let ParallelStep::Accepted {
            ingress, router, ..
        } = pre
        else {
            panic!("submit from idle must accept");
        };
        assert_eq!(ingress, IngressState::Pending);
        let unhidden = parallel_step(ingress, router, DispatchEvent::RouteLeft);
        match unhidden {
            ParallelStep::Accepted {
                participation,
                ingress,
                router,
                domain,
                ..
            } => {
                assert_eq!(participation, Participation::Shared);
                assert_eq!(ingress, IngressState::WaitLeft);
                assert_eq!(router, RouterState::SentLeft);
                assert_eq!(
                    domain,
                    vec![DispatchEffect::MarkLeft, DispatchEffect::DispatchLeft]
                );
            }
            ParallelStep::Refused { .. } => panic!("unhidden RouteLeft from pending must accept"),
        }
        let hidden = external_step(ingress, router, DispatchEvent::RouteLeft);
        assert!(hidden.external_transition_events().is_empty());
        match hidden {
            DispatchStep::Refused { reason, .. } => {
                assert_eq!(reason, "concealed event is not an external transition");
            }
            DispatchStep::Accepted { .. } => panic!("hiding must reject RouteLeft as a selector"),
        }
    }

    #[test]
    fn submit_hides_the_choice_and_returns_both_post_step_menus() {
        let before = external_menu(INITIAL_INGRESS, INITIAL_ROUTER);
        assert_eq!(before, vec![DispatchEvent::Submit]);
        let pre_hidden = parallel_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::Submit);
        let ParallelStep::Accepted {
            ingress: pending,
            router: still_idle,
            ..
        } = pre_hidden
        else {
            panic!("submit from idle must accept before the concealed step");
        };
        let menu_before_hidden = external_menu(pending, still_idle);
        assert!(
            menu_before_hidden.is_empty(),
            "pending offers no external event; the ack menus appear only after the concealed step"
        );
        let step = external_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::Submit);
        let trace = step.external_transition_events();
        assert_eq!(trace, vec!["Submit".to_string()]);
        assert!(trace
            .iter()
            .all(|event| event != "RouteLeft" && event != "RouteRight"));
        match step {
            DispatchStep::Accepted {
                participation,
                external_domain,
                continuations,
                ..
            } => {
                assert_eq!(participation, Participation::IngressOnly);
                assert_eq!(external_domain, vec![DispatchEffect::AcceptJob]);
                assert_eq!(continuations.len(), 2);
                assert!(continuations
                    .iter()
                    .all(|item| item.ingress != IngressState::Pending));
                assert_eq!(continuations[0].ingress, IngressState::WaitLeft);
                assert_eq!(continuations[0].router, RouterState::SentLeft);
                assert_eq!(
                    continuations[0].concealed_domain,
                    vec![DispatchEffect::MarkLeft, DispatchEffect::DispatchLeft]
                );
                assert_eq!(continuations[0].external_menu, vec![DispatchEvent::AckLeft]);
                assert_eq!(continuations[1].ingress, IngressState::WaitRight);
                assert_eq!(continuations[1].router, RouterState::SentRight);
                assert_eq!(
                    continuations[1].concealed_domain,
                    vec![DispatchEffect::MarkRight, DispatchEffect::DispatchRight]
                );
                assert_eq!(
                    continuations[1].external_menu,
                    vec![DispatchEvent::AckRight]
                );
                assert_ne!(continuations[0].external_menu, before);
                assert_ne!(continuations[1].external_menu, before);
                assert_ne!(continuations[0].external_menu, menu_before_hidden);
                assert_ne!(continuations[1].external_menu, menu_before_hidden);
            }
            DispatchStep::Refused { .. } => panic!("submit from idle must accept"),
        }
    }
}
