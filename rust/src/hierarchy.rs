//! Machine: hierarchical.
//!
//! Hierarchy structure: path, LCA fragment plan, parent-bubble dispatch.
//!
//! `plan_transition` orders fragments: exit inside-out exclusive of the lowest
//! common ancestor, then the transition, then handler domain, then enter
//! outside-in. The boundary applies those fragments and only then assigns the leaf.
//! Vignettes pass their own `parent_of` / `on_event`. There is no state trait.

use crate::effect::{accept_transition_cross_cutting, CrossCuttingEffect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectFragment<D> {
    pub cross_cutting: Vec<CrossCuttingEffect>,
    pub domain: Vec<D>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentedStepEffects<D> {
    pub fragments: Vec<EffectFragment<D>>,
}

impl<D> Default for FragmentedStepEffects<D> {
    fn default() -> Self {
        Self::empty()
    }
}

impl<D> FragmentedStepEffects<D> {
    pub fn empty() -> Self {
        Self {
            fragments: Vec::new(),
        }
    }

    /// Empty lists add no fragment, so export does not invent a blank unit.
    pub fn of(cross_cutting: Vec<CrossCuttingEffect>, domain: Vec<D>) -> Self {
        if cross_cutting.is_empty() && domain.is_empty() {
            Self::empty()
        } else {
            Self {
                fragments: vec![EffectFragment {
                    cross_cutting,
                    domain,
                }],
            }
        }
    }

    pub fn and(mut self, other: Self) -> Self {
        self.fragments.extend(other.fragments);
        self
    }

    pub fn export_labels(&self, domain_label: impl Fn(&D) -> String) -> Vec<String> {
        let mut labels = Vec::new();
        for fragment in &self.fragments {
            labels.extend(
                fragment
                    .cross_cutting
                    .iter()
                    .map(CrossCuttingEffect::export_label),
            );
            labels.extend(fragment.domain.iter().map(&domain_label));
        }
        labels
    }
}

/// Hierarchical pure result. `Unhandled` carries refuse fragments and no next leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HierarchyStep<S, D> {
    Handled {
        next: S,
        effects: FragmentedStepEffects<D>,
    },
    Unhandled {
        effects: FragmentedStepEffects<D>,
    },
}

impl<S, D> HierarchyStep<S, D> {
    pub fn effects(&self) -> &FragmentedStepEffects<D> {
        match self {
            HierarchyStep::Handled { effects, .. } | HierarchyStep::Unhandled { effects } => {
                effects
            }
        }
    }
}

pub fn path_from_root<S, P>(leaf: S, parent_of: P) -> Vec<S>
where
    S: Clone,
    P: Fn(&S) -> Option<S>,
{
    let mut chain = Vec::new();
    let mut node = Some(leaf);
    while let Some(current) = node {
        chain.push(current.clone());
        node = parent_of(&current);
    }
    chain.reverse();
    chain
}

/// Length of the shared superstate prefix. Enum equality stands in for Kotlin `===`.
pub fn common_prefix_length<S: PartialEq>(a: &[S], b: &[S]) -> usize {
    let n = a.len().min(b.len());
    let mut i = 0;
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

pub struct PlanTransition<'a, S, D> {
    pub from: &'a S,
    pub to: &'a S,
    pub event_label: &'a str,
    pub handler_domain: Vec<D>,
    pub machine_name: &'a str,
    pub transition_extras: Vec<CrossCuttingEffect>,
}

pub fn plan_transition<S, D, Name, Parent, Enter, Exit>(
    plan: PlanTransition<'_, S, D>,
    name_of: Name,
    parent_of: Parent,
    mut enter_effects: Enter,
    mut exit_effects: Exit,
) -> FragmentedStepEffects<D>
where
    S: Clone + PartialEq,
    Name: Fn(&S) -> String,
    Parent: Fn(&S) -> Option<S>,
    Enter: FnMut(&S, &str) -> FragmentedStepEffects<D>,
    Exit: FnMut(&S, &str) -> FragmentedStepEffects<D>,
{
    let PlanTransition {
        from,
        to,
        event_label,
        handler_domain,
        machine_name,
        transition_extras,
    } = plan;
    let from_path = path_from_root(from.clone(), &parent_of);
    let to_path = path_from_root(to.clone(), &parent_of);
    let lca_index = common_prefix_length(&from_path, &to_path);
    let mut assembled = FragmentedStepEffects::empty();

    // Indices at and after the LCA prefix: exit leaf toward the ancestor, exclusive of the LCA node.
    for state in from_path.iter().take(from_path.len()).skip(lca_index).rev() {
        assembled = assembled.and(exit_effects(state, machine_name));
    }

    assembled = assembled.and(FragmentedStepEffects::of(
        accept_transition_cross_cutting(
            machine_name,
            &name_of(from),
            event_label,
            &name_of(to),
            transition_extras,
        ),
        Vec::new(),
    ));

    assembled = assembled.and(FragmentedStepEffects::of(Vec::new(), handler_domain));

    for state in to_path.iter().skip(lca_index) {
        assembled = assembled.and(enter_effects(state, machine_name));
    }

    assembled
}

pub fn dispatch_with_delegation<S, E, R, Parent, On, Un>(
    start: S,
    event: &E,
    current_leaf: S,
    parent_of: Parent,
    mut on_event: On,
    mut is_unhandled: Un,
    unhandled: R,
) -> R
where
    S: Clone,
    R: Clone,
    Parent: Fn(&S) -> Option<S>,
    On: FnMut(&S, &E, &S) -> R,
    Un: FnMut(&R) -> bool,
{
    let mut node = Some(start);
    while let Some(current) = node {
        let result = on_event(&current, event, &current_leaf);
        if !is_unhandled(&result) {
            return result;
        }
        node = parent_of(&current);
    }
    unhandled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::metric_inc;

    #[derive(Clone, PartialEq, Eq, Debug)]
    enum Node {
        Root,
        Mid,
        Leaf,
        Other,
    }

    fn parent(node: &Node) -> Option<Node> {
        match node {
            Node::Leaf => Some(Node::Mid),
            Node::Mid => Some(Node::Root),
            Node::Root | Node::Other => None,
        }
    }

    #[test]
    fn path_is_root_to_leaf() {
        let path = path_from_root(Node::Leaf, parent);
        assert_eq!(path, vec![Node::Root, Node::Mid, Node::Leaf]);
    }

    #[test]
    fn plan_exits_inside_out_then_enters_outside_in() {
        let effects = plan_transition(
            PlanTransition {
                from: &Node::Leaf,
                to: &Node::Other,
                event_label: "Go",
                handler_domain: Vec::<String>::new(),
                machine_name: "Demo",
                transition_extras: vec![metric_inc("demo.extra")],
            },
            |n| format!("{n:?}"),
            parent,
            |node, _| {
                FragmentedStepEffects::of(
                    vec![crate::effect::audit_entry(
                        "Demo",
                        &format!("enter-{node:?}"),
                        None,
                    )],
                    vec![format!("enter-{node:?}")],
                )
            },
            |node, _| {
                FragmentedStepEffects::of(
                    vec![crate::effect::audit_exit(
                        "Demo",
                        &format!("exit-{node:?}"),
                        None,
                    )],
                    vec![format!("exit-{node:?}")],
                )
            },
        );
        let labels = effects.export_labels(|d| d.clone());
        assert_eq!(
            labels,
            vec![
                "Audit.LogExit(exit-Leaf)",
                "exit-Leaf",
                "Audit.LogExit(exit-Mid)",
                "exit-Mid",
                "Audit.LogExit(exit-Root)",
                "exit-Root",
                "Audit.LogTransition",
                "Metric.Inc(fsm.transitions)",
                "Metric.Inc(demo.extra)",
                "Audit.LogEntry(enter-Other)",
                "enter-Other",
            ]
        );
    }
}
