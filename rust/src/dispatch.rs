//! Machine: hiding and internal events.
//!
//! Live dispatch. `offer` applies `external_step`. A concealed name is refused.
//! A visible accept stores every post-hidden continuation. Branch domain runs
//! only when a later visible offer selects that continuation.

pub mod policy;

use crate::bag::RecordingBag;
use crate::boundary::apply_refusal;
use crate::effect::{apply_cross_cutting, CrossCuttingEnv};

use policy::{
    configuration_label, external_menu, external_refusal, external_step, DispatchEffect,
    DispatchEvent, DispatchStep, IngressState, RouterState, INITIAL_INGRESS, INITIAL_ROUTER,
};

/// The recorded write delivered when a continuation is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchOp {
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

impl DispatchOp {
    pub fn label(self) -> &'static str {
        match self {
            DispatchOp::AcceptJob => "AcceptJob",
            DispatchOp::MarkLeft => "MarkLeft",
            DispatchOp::MarkRight => "MarkRight",
            DispatchOp::ConfirmLeft => "ConfirmLeft",
            DispatchOp::ConfirmRight => "ConfirmRight",
            DispatchOp::DispatchLeft => "DispatchLeft",
            DispatchOp::DispatchRight => "DispatchRight",
            DispatchOp::ClearLeft => "ClearLeft",
            DispatchOp::ClearRight => "ClearRight",
        }
    }
}

/// One possible configuration. `concealed` is that branch's hidden domain, not yet performed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct World {
    pub ingress: IngressState,
    pub router: RouterState,
    pub concealed: Vec<DispatchEffect>,
}

/// Performs each domain intent in list order. Does not assign the mode or emit cross-cutting.
pub fn apply_domain_dispatch(domain: &[DispatchEffect], port: &mut RecordingBag<DispatchOp>) {
    for effect in domain {
        let op = match effect {
            DispatchEffect::AcceptJob => DispatchOp::AcceptJob,
            DispatchEffect::MarkLeft => DispatchOp::MarkLeft,
            DispatchEffect::MarkRight => DispatchOp::MarkRight,
            DispatchEffect::ConfirmLeft => DispatchOp::ConfirmLeft,
            DispatchEffect::ConfirmRight => DispatchOp::ConfirmRight,
            DispatchEffect::DispatchLeft => DispatchOp::DispatchLeft,
            DispatchEffect::DispatchRight => DispatchOp::DispatchRight,
            DispatchEffect::ClearLeft => DispatchOp::ClearLeft,
            DispatchEffect::ClearRight => DispatchOp::ClearRight,
        };
        port.record(op);
    }
}

/// Owns the set of continuations, `CrossCuttingEnv`, and the port.
pub struct Dispatch {
    pub worlds: Vec<World>,
    pub cross_cutting: CrossCuttingEnv,
    pub ops: RecordingBag<DispatchOp>,
}

impl Dispatch {
    pub fn new() -> Self {
        Self {
            worlds: vec![World {
                ingress: INITIAL_INGRESS,
                router: INITIAL_ROUTER,
                concealed: Vec::new(),
            }],
            cross_cutting: CrossCuttingEnv::new(),
            ops: RecordingBag::new(),
        }
    }

    /// Menus the environment can offer, one per current continuation.
    pub fn external_menus(&self) -> Vec<Vec<DispatchEvent>> {
        self.worlds
            .iter()
            .map(|world| external_menu(world.ingress, world.router))
            .collect()
    }

    /// Offers `event`. A concealed name does not change worlds or perform domain.
    /// A visible accept performs the selected continuation's concealed domain, then
    /// that offer's domain, and drops the other continuations.
    pub fn offer(&mut self, event: DispatchEvent) -> bool {
        if policy::is_concealed(event) {
            apply_refusal(
                &external_refusal(
                    &self.configuration(),
                    event,
                    "concealed event is not an external transition",
                ),
                &mut self.cross_cutting,
            );
            return false;
        }
        let accepted = self
            .worlds
            .iter()
            .filter_map(
                |world| match external_step(world.ingress, world.router, event) {
                    DispatchStep::Accepted {
                        cross_cutting,
                        external_domain,
                        continuations,
                        ..
                    } => Some((
                        world.concealed.clone(),
                        cross_cutting,
                        external_domain,
                        continuations,
                    )),
                    DispatchStep::Refused { .. } => None,
                },
            )
            .collect::<Vec<_>>();
        if accepted.is_empty() {
            apply_refusal(
                &external_refusal(
                    &self.configuration(),
                    event,
                    "event not offered by any current continuation",
                ),
                &mut self.cross_cutting,
            );
            return false;
        }
        let mut worlds = Vec::new();
        for (concealed, cross_cutting, external_domain, continuations) in accepted {
            apply_cross_cutting(&cross_cutting, &mut self.cross_cutting);
            apply_domain_dispatch(&concealed, &mut self.ops);
            apply_domain_dispatch(&external_domain, &mut self.ops);
            for continuation in continuations {
                worlds.push(World {
                    ingress: continuation.ingress,
                    router: continuation.router,
                    concealed: continuation.concealed_domain,
                });
            }
        }
        self.worlds = worlds;
        true
    }

    fn configuration(&self) -> String {
        self.worlds
            .iter()
            .map(|world| configuration_label(world.ingress, world.router))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

impl Default for Dispatch {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::RecordKind;

    fn transition_events(dispatch: &Dispatch) -> Vec<String> {
        dispatch
            .cross_cutting
            .log
            .snapshot()
            .iter()
            .filter(|record| record.kind == RecordKind::Transition)
            .filter_map(|record| record.event.clone())
            .collect()
    }

    #[test]
    fn concealed_offer_from_idle_is_not_an_external_transition() {
        let pure = external_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::RouteLeft);
        assert!(pure.external_transition_events().is_empty());
        match pure {
            DispatchStep::Refused { .. } => {}
            DispatchStep::Accepted { .. } => panic!("RouteLeft must not be taken"),
        }

        let mut dispatch = Dispatch::new();
        let menus = dispatch.external_menus();
        assert!(!dispatch.offer(DispatchEvent::RouteLeft));
        assert_eq!(dispatch.external_menus(), menus);
        assert!(dispatch.ops.is_empty());
        assert!(transition_events(&dispatch).is_empty());
        assert_eq!(dispatch.worlds.len(), 1);
        assert_eq!(dispatch.worlds[0].ingress, IngressState::Idle);
        assert_eq!(dispatch.worlds[0].router, RouterState::Idle);
        assert_eq!(dispatch.cross_cutting.metrics.get("dispatch.refuse"), 1);
    }

    #[test]
    fn submit_runs_the_concealed_step_and_exposes_both_post_step_menus() {
        let mut dispatch = Dispatch::new();
        let before = dispatch.external_menus();
        assert_eq!(before, vec![vec![DispatchEvent::Submit]]);
        let pure = external_step(INITIAL_INGRESS, INITIAL_ROUTER, DispatchEvent::Submit);
        let DispatchStep::Accepted { continuations, .. } = &pure else {
            panic!("submit from idle must accept");
        };
        assert!(pure
            .external_transition_events()
            .iter()
            .all(|event| event != "RouteLeft" && event != "RouteRight"));
        assert_eq!(
            pure.external_transition_events(),
            vec!["Submit".to_string()]
        );

        assert!(dispatch.offer(DispatchEvent::Submit));
        assert_eq!(dispatch.ops.items(), &[DispatchOp::AcceptJob]);
        assert_eq!(transition_events(&dispatch), vec!["Submit".to_string()]);
        assert_eq!(dispatch.worlds.len(), 2);
        assert!(dispatch
            .worlds
            .iter()
            .all(|world| world.ingress != IngressState::Pending));
        assert_eq!(dispatch.worlds[0].ingress, IngressState::WaitLeft);
        assert_eq!(dispatch.worlds[0].router, RouterState::SentLeft);
        assert_eq!(
            dispatch.worlds[0].concealed,
            vec![DispatchEffect::MarkLeft, DispatchEffect::DispatchLeft]
        );
        assert_eq!(dispatch.worlds[1].ingress, IngressState::WaitRight);
        assert_eq!(dispatch.worlds[1].router, RouterState::SentRight);
        assert_eq!(
            dispatch.external_menus(),
            vec![vec![DispatchEvent::AckLeft], vec![DispatchEvent::AckRight],]
        );
        assert_eq!(dispatch.external_menus()[0], continuations[0].external_menu);
        assert_ne!(dispatch.external_menus(), before);
    }

    #[test]
    fn hidden_offer_after_submit_does_not_select_a_branch() {
        let mut dispatch = Dispatch::new();
        assert!(dispatch.offer(DispatchEvent::Submit));
        let menus = dispatch.external_menus();
        let ops = dispatch.ops.items().to_vec();
        assert!(!dispatch.offer(DispatchEvent::RouteLeft));
        assert!(!dispatch.offer(DispatchEvent::RouteRight));
        assert_eq!(dispatch.external_menus(), menus);
        assert_eq!(dispatch.ops.items(), ops.as_slice());
        assert_eq!(dispatch.worlds.len(), 2);
        assert_eq!(transition_events(&dispatch), vec!["Submit".to_string()]);
    }

    #[test]
    fn ack_left_performs_only_the_left_continuation() {
        let mut dispatch = Dispatch::new();
        assert!(dispatch.offer(DispatchEvent::Submit));
        assert!(dispatch.offer(DispatchEvent::AckLeft));
        assert_eq!(
            dispatch.ops.items(),
            &[
                DispatchOp::AcceptJob,
                DispatchOp::MarkLeft,
                DispatchOp::DispatchLeft,
                DispatchOp::ConfirmLeft,
                DispatchOp::ClearLeft,
            ]
        );
        assert_eq!(dispatch.worlds.len(), 1);
        assert_eq!(dispatch.worlds[0].ingress, IngressState::Idle);
        assert_eq!(dispatch.worlds[0].router, RouterState::Idle);
        assert!(dispatch.worlds[0].concealed.is_empty());
        assert!(dispatch.ops.items().iter().all(|op| !matches!(
            op,
            DispatchOp::MarkRight
                | DispatchOp::DispatchRight
                | DispatchOp::ConfirmRight
                | DispatchOp::ClearRight
        )));
    }

    #[test]
    fn ack_right_performs_only_the_right_continuation() {
        let mut dispatch = Dispatch::new();
        assert!(dispatch.offer(DispatchEvent::Submit));
        assert!(dispatch.offer(DispatchEvent::AckRight));
        assert_eq!(
            dispatch.ops.items(),
            &[
                DispatchOp::AcceptJob,
                DispatchOp::MarkRight,
                DispatchOp::DispatchRight,
                DispatchOp::ConfirmRight,
                DispatchOp::ClearRight,
            ]
        );
        assert!(dispatch.ops.items().iter().all(|op| !matches!(
            op,
            DispatchOp::MarkLeft
                | DispatchOp::DispatchLeft
                | DispatchOp::ConfirmLeft
                | DispatchOp::ClearLeft
        )));
    }
}
