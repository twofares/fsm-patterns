//! Machine: automatic (ε).
//!
//! Pure drain of eventless (ε) transitions.
//!
//! Success means the state is quiescent. Bound and cycle are hard errors.
//! There is no truncated-success flag. Default cap is 32.
//! The helper does not apply sinks. The caller applies each microstep.

pub const DEFAULT_MAX_MICROSTEPS: i64 = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomaticDrainResult<S, R> {
    pub final_state: S,
    pub microsteps: Vec<R>,
}

/// Bound and cycle are different failures. Neither is `Ok`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrainFailure {
    InvalidCap { max_microsteps: i64 },
    Bound { steps_taken: usize },
    Cycle { steps_taken: usize },
}

impl std::fmt::Display for DrainFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DrainFailure::InvalidCap { max_microsteps } => {
                write!(f, "max_microsteps must be >= 0, was {max_microsteps}")
            }
            DrainFailure::Bound { steps_taken } => {
                write!(f, "BOUND after {steps_taken} microsteps")
            }
            DrainFailure::Cycle { steps_taken } => {
                write!(f, "CYCLE after {steps_taken} microsteps")
            }
        }
    }
}

impl std::error::Error for DrainFailure {}

pub fn drain_automatic<S, R>(
    start: S,
    mut automatic_step: impl FnMut(&S) -> Option<R>,
    mut next_of: impl FnMut(&R) -> S,
    detect_cycles: bool,
    max_microsteps: i64,
) -> Result<AutomaticDrainResult<S, R>, DrainFailure>
where
    S: Clone + PartialEq,
{
    if max_microsteps < 0 {
        return Err(DrainFailure::InvalidCap { max_microsteps });
    }
    let mut microsteps = Vec::new();
    let mut seen = vec![start.clone()];
    let mut current = start;
    for _ in 0..max_microsteps {
        let Some(step) = automatic_step(&current) else {
            return Ok(AutomaticDrainResult {
                final_state: current,
                microsteps,
            });
        };
        let next = next_of(&step);
        microsteps.push(step);
        if detect_cycles && seen.iter().any(|s| s == &next) {
            return Err(DrainFailure::Cycle {
                steps_taken: microsteps.len(),
            });
        }
        seen.push(next.clone());
        current = next;
    }
    if automatic_step(&current).is_some() {
        return Err(DrainFailure::Bound {
            steps_taken: microsteps.len(),
        });
    }
    Ok(AutomaticDrainResult {
        final_state: current,
        microsteps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain<'a>(edges: &'a [(&'a str, &'a str)]) -> impl Fn(&String) -> Option<String> + 'a {
        move |state| {
            edges
                .iter()
                .find(|(from, _)| *from == state)
                .map(|(_, to)| (*to).to_string())
        }
    }

    #[test]
    fn empty_drain_stays_put() {
        let result = drain_automatic(
            "A".to_string(),
            |_s: &String| None::<String>,
            |s: &String| s.clone(),
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .expect("quiescent");
        assert_eq!(result.final_state, "A");
        assert!(result.microsteps.is_empty());
    }

    #[test]
    fn multi_hop_follows_until_quiescent() {
        let edges = [("A", "B"), ("B", "C"), ("C", "D")];
        let result = drain_automatic(
            "A".to_string(),
            chain(&edges),
            |s: &String| s.clone(),
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .expect("chain");
        assert_eq!(result.final_state, "D");
        assert_eq!(result.microsteps, vec!["B", "C", "D"]);
    }

    #[test]
    fn cycle_is_a_hard_cycle_failure() {
        let edges = [("A", "B"), ("B", "C"), ("C", "A")];
        let err = drain_automatic(
            "A".to_string(),
            chain(&edges),
            |s: &String| s.clone(),
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .expect_err("cycle");
        assert_eq!(err, DrainFailure::Cycle { steps_taken: 3 });
    }

    #[test]
    fn self_loop_is_a_cycle_on_the_first_microstep() {
        let err = drain_automatic(
            "A".to_string(),
            chain(&[("A", "A")]),
            |s: &String| s.clone(),
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .expect_err("self-loop");
        assert_eq!(err, DrainFailure::Cycle { steps_taken: 1 });
    }

    #[test]
    fn cycle_without_detection_fails_as_bound() {
        let err = drain_automatic(
            "A".to_string(),
            chain(&[("A", "A")]),
            |s: &String| s.clone(),
            false,
            4,
        )
        .expect_err("bound");
        assert_eq!(err, DrainFailure::Bound { steps_taken: 4 });
    }

    #[test]
    fn chain_past_the_default_cap_is_bound_not_success() {
        let edges: Vec<(String, String)> = (0..40)
            .map(|i| (format!("S{i}"), format!("S{}", i + 1)))
            .collect();
        let err = drain_automatic(
            "S0".to_string(),
            |state: &String| {
                edges
                    .iter()
                    .find(|(from, _)| from == state)
                    .map(|(_, to)| to.clone())
            },
            |s: &String| s.clone(),
            true,
            DEFAULT_MAX_MICROSTEPS,
        )
        .expect_err("bound");
        assert_eq!(
            err,
            DrainFailure::Bound {
                steps_taken: DEFAULT_MAX_MICROSTEPS as usize
            }
        );
        assert!(matches!(err, DrainFailure::Bound { .. }));
    }

    #[test]
    fn exact_cap_then_quiescent_is_success() {
        let edges = [("A", "B"), ("B", "C")];
        let result = drain_automatic(
            "A".to_string(),
            chain(&edges),
            |s: &String| s.clone(),
            true,
            2,
        )
        .expect("exact");
        assert_eq!(result.final_state, "C");
        assert_eq!(result.microsteps.len(), 2);
    }

    #[test]
    fn zero_cap_is_success_only_when_quiescent() {
        let ok = drain_automatic(
            "A".to_string(),
            |_s: &String| None::<String>,
            |s: &String| s.clone(),
            true,
            0,
        )
        .expect("empty");
        assert_eq!(ok.final_state, "A");
        let err = drain_automatic(
            "A".to_string(),
            chain(&[("A", "B")]),
            |s: &String| s.clone(),
            true,
            0,
        )
        .expect_err("bound");
        assert_eq!(err, DrainFailure::Bound { steps_taken: 0 });
    }

    #[test]
    fn negative_cap_is_not_a_success() {
        let err = drain_automatic(
            "A".to_string(),
            |_s: &String| None::<String>,
            |s: &String| s.clone(),
            true,
            -1,
        )
        .expect_err("cap");
        assert_eq!(err, DrainFailure::InvalidCap { max_microsteps: -1 });
    }
}
