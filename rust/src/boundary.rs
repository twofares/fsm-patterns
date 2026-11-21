//! Machine: apply paths for flat (total), CSP / partial, hierarchical, and orthogonal guards.
//!
//! Shared boundary helpers. Vignettes call these. They do not register transitions.
//!
//! Assign-then-apply (`apply_accepted`, `apply_offer`): assign, then cross-cutting,
//! then domain. Domain runs only on accept.
//! Refuse-only (`apply_refusal`): cross-cutting, no assign, no domain.
//! Fragments (`apply_fragments`): each fragment's cross-cutting then domain.
//! The caller assigns the leaf after fragments return.

use crate::effect::{
    apply_cross_cutting, CrossCuttingEffect, CrossCuttingEnv, OfferOutcome, StepResult,
};
use crate::hierarchy::FragmentedStepEffects;

pub fn apply_accepted<S, D, P>(
    result: &StepResult<S, D>,
    env: &mut CrossCuttingEnv,
    port: &mut P,
    mut apply_domain: impl FnMut(&[D], &mut P),
    mut assign: impl FnMut(&S),
) {
    assign(&result.next);
    apply_cross_cutting(&result.cross_cutting, env);
    apply_domain(&result.domain, port);
}

pub fn apply_offer<S, D, P>(
    result: &OfferOutcome<S, D>,
    env: &mut CrossCuttingEnv,
    port: &mut P,
    mut apply_domain: impl FnMut(&[D], &mut P),
    mut assign: impl FnMut(&S),
) {
    assign(result.next());
    apply_cross_cutting(result.cross_cutting(), env);
    if let OfferOutcome::Accepted { domain, .. } = result {
        apply_domain(domain, port);
    }
}

pub fn apply_refusal(cross_cutting: &[CrossCuttingEffect], env: &mut CrossCuttingEnv) {
    apply_cross_cutting(cross_cutting, env);
}

pub fn apply_fragments<D, P>(
    effects: &FragmentedStepEffects<D>,
    env: &mut CrossCuttingEnv,
    port: &mut P,
    mut apply_domain: impl FnMut(&[D], &mut P),
) {
    for fragment in &effects.fragments {
        apply_cross_cutting(&fragment.cross_cutting, env);
        apply_domain(&fragment.domain, port);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::effect::{audit_transition, metric_inc, CrossCuttingEffect, StepResult};
    use crate::hierarchy::{EffectFragment, FragmentedStepEffects};

    #[test]
    fn apply_accepted_assigns_then_cross_cutting_then_domain() {
        let mut env = CrossCuttingEnv::new();
        let metrics = env.metrics.share();
        let mut port: Vec<String> = Vec::new();
        let state = Rc::new(RefCell::new("Red".to_string()));
        let order = Rc::new(RefCell::new(Vec::new()));
        let result = StepResult {
            next: "Green".to_string(),
            cross_cutting: vec![
                audit_transition("Light", "Red", "Tick", "Green"),
                metric_inc("light.ticks"),
            ],
            domain: vec!["DriveLamp(Green)".to_string()],
        };
        let order_domain = Rc::clone(&order);
        let order_assign = Rc::clone(&order);
        let state_assign = Rc::clone(&state);
        apply_accepted(
            &result,
            &mut env,
            &mut port,
            |domain, port| {
                order_domain
                    .borrow_mut()
                    .push(if metrics.get("light.ticks") == 1 {
                        "cc-before-domain"
                    } else {
                        "cc-missing"
                    });
                port.extend(domain.iter().cloned());
                order_domain.borrow_mut().push("domain");
            },
            |next| {
                order_assign.borrow_mut().push("assign");
                *state_assign.borrow_mut() = next.clone();
            },
        );
        assert_eq!(
            order.borrow().as_slice(),
            ["assign", "cc-before-domain", "domain"]
        );
        assert_eq!(state.borrow().as_str(), "Green");
        assert_eq!(port, vec!["DriveLamp(Green)".to_string()]);
        assert_eq!(env.metrics.get("light.ticks"), 1);
        assert_eq!(
            env.log.snapshot()[0].kind,
            crate::log::RecordKind::Transition
        );
    }

    #[test]
    fn apply_offer_refuse_runs_assign_and_cross_cutting_and_skips_domain() {
        let mut env = CrossCuttingEnv::new();
        let mut port: Vec<String> = Vec::new();
        let mut state = "Closed".to_string();
        let mut domain_calls = 0;
        let refused: OfferOutcome<String, String> = OfferOutcome::Refused {
            reason: "not in menu".into(),
            next: "Closed".to_string(),
            cross_cutting: vec![metric_inc("csp.refuse")],
        };
        apply_offer(
            &refused,
            &mut env,
            &mut port,
            |_domain, _port| domain_calls += 1,
            |next| state = next.clone(),
        );
        assert_eq!(domain_calls, 0);
        assert!(port.is_empty());
        assert_eq!(state, "Closed");
        assert_eq!(env.metrics.get("csp.refuse"), 1);
    }

    #[test]
    fn apply_offer_accept_runs_domain_after_assign() {
        let mut env = CrossCuttingEnv::new();
        let mut port = Vec::new();
        let order = Rc::new(RefCell::new(Vec::new()));
        let accepted = OfferOutcome::Accepted {
            next: "Opened".to_string(),
            cross_cutting: vec![metric_inc("csp.accept")],
            domain: vec!["OpenHandle".to_string()],
        };
        let order_domain = Rc::clone(&order);
        let order_assign = Rc::clone(&order);
        apply_offer(
            &accepted,
            &mut env,
            &mut port,
            |domain, port| {
                order_domain.borrow_mut().push("domain");
                port.extend(domain.iter().cloned());
            },
            |_| order_assign.borrow_mut().push("assign"),
        );
        assert_eq!(order.borrow().as_slice(), ["assign", "domain"]);
        assert_eq!(port, vec!["OpenHandle".to_string()]);
    }

    #[test]
    fn apply_refusal_is_cross_cutting_only() {
        let mut env = CrossCuttingEnv::new();
        apply_refusal(
            &[CrossCuttingEffect::Metric(crate::effect::Metric::Inc {
                name: "door.refuse".into(),
                delta: 1,
            })],
            &mut env,
        );
        assert_eq!(env.metrics.get("door.refuse"), 1);
        assert!(env.log.snapshot().is_empty());
    }

    #[test]
    fn apply_fragments_pairs_cross_cutting_then_domain_and_does_not_assign() {
        let mut env = CrossCuttingEnv::new();
        let mut port = Vec::new();
        let mut state = "Offline".to_string();
        let mut order = Vec::new();
        let effects = FragmentedStepEffects {
            fragments: vec![
                EffectFragment {
                    cross_cutting: vec![metric_inc("exit")],
                    domain: vec!["Cancel".to_string()],
                },
                EffectFragment {
                    cross_cutting: vec![metric_inc("enter")],
                    domain: vec!["OpenSession".to_string()],
                },
            ],
        };
        apply_fragments(&effects, &mut env, &mut port, |domain, port| {
            order.push(format!("domain:{}", domain[0]));
            port.extend(domain.iter().cloned());
        });
        // Caller assigns after fragments. This helper leaves state alone.
        assert_eq!(state, "Offline");
        assert_eq!(
            order,
            vec![
                "domain:Cancel".to_string(),
                "domain:OpenSession".to_string()
            ]
        );
        assert_eq!(env.metrics.get("exit"), 1);
        assert_eq!(env.metrics.get("enter"), 1);
        let _ = &mut state;
    }
}
