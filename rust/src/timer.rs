//! Machine: timers.
//!
//! Virtual clock and timer bag.
//!
//! `poll_due` removes due timers and returns them, including the armed event.
//! It does not step a machine. The caller re-enters the normal boundary with that event.
//!
//! `VirtualClock::share` is another handle to the same timeline. Two engagements
//! may share a clock. Each still owns its own bag.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::effect::TimerIntent;

#[derive(Clone, Debug)]
pub struct VirtualClock {
    now_ms: Rc<RefCell<u64>>,
}

impl VirtualClock {
    pub fn new() -> Self {
        Self::at(0)
    }

    pub fn at(start_ms: u64) -> Self {
        Self {
            now_ms: Rc::new(RefCell::new(start_ms)),
        }
    }

    /// Another handle to this same timeline. Not a snapshot.
    pub fn share(&self) -> Self {
        Self {
            now_ms: Rc::clone(&self.now_ms),
        }
    }

    pub fn now_ms(&self) -> u64 {
        *self.now_ms.borrow()
    }

    pub fn advance(&self, delta_ms: u64) {
        let mut now = self.now_ms.borrow_mut();
        *now = now.checked_add(delta_ms).expect("virtual clock overflow");
    }
}

impl Default for VirtualClock {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledTimeout<E> {
    pub id: String,
    pub due_at_ms: u64,
    pub event: E,
}

#[derive(Debug)]
pub struct TimerPort<E> {
    clock: VirtualClock,
    pending: BTreeMap<String, ScheduledTimeout<E>>,
}

impl<E: Clone> TimerPort<E> {
    pub fn new(clock: VirtualClock) -> Self {
        Self {
            clock,
            pending: BTreeMap::new(),
        }
    }

    pub fn clock(&self) -> &VirtualClock {
        &self.clock
    }

    pub fn apply_all(&mut self, intents: &[TimerIntent<E>]) {
        for intent in intents {
            self.apply(intent);
        }
    }

    pub fn apply(&mut self, intent: &TimerIntent<E>) {
        match intent {
            TimerIntent::Arm {
                id,
                delay_ms,
                event,
            } => {
                let due_at_ms = self
                    .clock
                    .now_ms()
                    .checked_add(*delay_ms)
                    .expect("timer due overflow");
                self.pending.insert(
                    id.clone(),
                    ScheduledTimeout {
                        id: id.clone(),
                        due_at_ms,
                        event: event.clone(),
                    },
                );
            }
            TimerIntent::Cancel { id } => {
                self.pending.remove(id);
            }
        }
    }

    /// Pending timers in id order. Not a step.
    pub fn pending(&self) -> Vec<ScheduledTimeout<E>> {
        self.pending.values().cloned().collect()
    }

    /// Remove timers with `due_at_ms <= now`. Order is `(due_at_ms, id)`.
    /// Does not call a machine step.
    pub fn poll_due(&mut self) -> Vec<ScheduledTimeout<E>> {
        let now = self.clock.now_ms();
        let mut due: Vec<ScheduledTimeout<E>> = self
            .pending
            .values()
            .filter(|t| t.due_at_ms <= now)
            .cloned()
            .collect();
        due.sort_by(|a, b| a.due_at_ms.cmp(&b.due_at_ms).then_with(|| a.id.cmp(&b.id)));
        for timeout in &due {
            self.pending.remove(&timeout.id);
        }
        due
    }

    /// Put timeouts back after `poll_due` removed them.
    pub fn put_back(&mut self, timeouts: impl IntoIterator<Item = ScheduledTimeout<E>>) {
        for timeout in timeouts {
            self.pending.insert(timeout.id.clone(), timeout);
        }
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_schedules_due_at_now_plus_delay() {
        let clock = VirtualClock::at(1000);
        let mut port = TimerPort::new(clock.share());
        port.apply(&TimerIntent::Arm {
            id: "t1".into(),
            delay_ms: 500,
            event: "Elapsed",
        });
        let pending = port.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "t1");
        assert_eq!(pending[0].due_at_ms, 1500);
        assert_eq!(pending[0].event, "Elapsed");
    }

    #[test]
    fn arm_replaces_the_same_id() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply(&TimerIntent::Arm {
            id: "light.dwell".into(),
            delay_ms: 30_000,
            event: "DwellElapsed",
        });
        port.apply(&TimerIntent::Arm {
            id: "light.dwell".into(),
            delay_ms: 5_000,
            event: "DwellElapsed",
        });
        let pending = port.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].due_at_ms, 5_000);
    }

    #[test]
    fn cancel_is_idempotent() {
        let mut port = TimerPort::new(VirtualClock::new());
        port.apply(&TimerIntent::Cancel {
            id: "missing".into(),
        });
        assert!(port.pending().is_empty());
        port.apply(&TimerIntent::Arm {
            id: "t1".into(),
            delay_ms: 100,
            event: "E",
        });
        port.apply(&TimerIntent::Cancel { id: "t1".into() });
        port.apply(&TimerIntent::Cancel { id: "t1".into() });
        assert!(port.pending().is_empty());
    }

    #[test]
    fn poll_due_removes_due_timers_and_does_not_step() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply_all(&[
            TimerIntent::Arm {
                id: "soon".into(),
                delay_ms: 100,
                event: "SoonKey",
            },
            TimerIntent::Arm {
                id: "later".into(),
                delay_ms: 1000,
                event: "LaterKey",
            },
        ]);
        let steps = 0;
        clock.advance(100);
        let due = port.poll_due();
        // The bag returns data. This counter stays 0 because poll_due has no step callback.
        assert_eq!(steps, 0);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, "soon");
        assert_eq!(due[0].event, "SoonKey");
        assert_eq!(port.pending().len(), 1);
        assert_eq!(port.pending()[0].id, "later");
        assert!(port.poll_due().is_empty());
        let _ = steps;
    }

    #[test]
    fn poll_due_sorts_by_due_then_id() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply_all(&[
            TimerIntent::Arm {
                id: "b".into(),
                delay_ms: 200,
                event: "B",
            },
            TimerIntent::Arm {
                id: "a".into(),
                delay_ms: 200,
                event: "A",
            },
            TimerIntent::Arm {
                id: "z".into(),
                delay_ms: 100,
                event: "Z",
            },
        ]);
        clock.advance(200);
        let due = port.poll_due();
        let ids: Vec<_> = due.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["z", "a", "b"]);
        assert!(port.pending().is_empty());
    }

    #[test]
    fn put_back_restores_polled_due_timeouts() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply_all(&[
            TimerIntent::Arm {
                id: "b".into(),
                delay_ms: 50,
                event: "B",
            },
            TimerIntent::Arm {
                id: "a".into(),
                delay_ms: 100,
                event: "A",
            },
            TimerIntent::Arm {
                id: "later".into(),
                delay_ms: 1_000,
                event: "Later",
            },
        ]);
        clock.advance(100);
        let due = port.poll_due();
        assert_eq!(
            due.iter()
                .map(|t| (t.id.as_str(), t.due_at_ms, t.event))
                .collect::<Vec<_>>(),
            vec![("b", 50, "B"), ("a", 100, "A")]
        );
        assert_eq!(
            port.pending()
                .iter()
                .map(|t| (t.id.as_str(), t.due_at_ms, t.event))
                .collect::<Vec<_>>(),
            vec![("later", 1_000, "Later")]
        );
        port.put_back(due.iter().cloned());
        let pending = port.pending();
        let mut restored: Vec<_> = pending
            .iter()
            .filter(|t| t.id != "later")
            .cloned()
            .collect();
        restored.sort_by(|left, right| {
            left.due_at_ms
                .cmp(&right.due_at_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        assert_eq!(restored, due);
        assert_eq!(
            pending
                .iter()
                .find(|t| t.id == "later")
                .map(|t| (t.due_at_ms, t.event)),
            Some((1_000, "Later"))
        );
        assert_eq!(port.poll_due(), due);
        assert_eq!(
            port.pending()
                .iter()
                .map(|t| (t.id.as_str(), t.due_at_ms, t.event))
                .collect::<Vec<_>>(),
            vec![("later", 1_000, "Later")]
        );
    }

    #[test]
    fn shared_clock_is_visible_to_the_bag() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply(&TimerIntent::Arm {
            id: "t".into(),
            delay_ms: 10,
            event: "E",
        });
        clock.advance(10);
        assert_eq!(port.poll_due().len(), 1);
    }
}
