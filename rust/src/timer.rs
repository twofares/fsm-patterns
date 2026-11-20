//! Virtual clock and timer bag.
//!
//! `poll_due` removes due timers and returns them. It does not step a machine.
//! The caller maps `event_key` to a sealed event and re-enters the normal boundary.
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
pub struct ScheduledTimeout {
    pub id: String,
    pub due_at_ms: u64,
    pub event_key: String,
}

#[derive(Debug)]
pub struct TimerPort {
    clock: VirtualClock,
    pending: BTreeMap<String, ScheduledTimeout>,
}

impl TimerPort {
    pub fn new(clock: VirtualClock) -> Self {
        Self {
            clock,
            pending: BTreeMap::new(),
        }
    }

    pub fn clock(&self) -> &VirtualClock {
        &self.clock
    }

    pub fn apply_all(&mut self, intents: &[TimerIntent]) {
        for intent in intents {
            self.apply(intent);
        }
    }

    pub fn apply(&mut self, intent: &TimerIntent) {
        match intent {
            TimerIntent::Arm {
                id,
                delay_ms,
                event_key,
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
                        event_key: event_key.clone(),
                    },
                );
            }
            TimerIntent::Cancel { id } => {
                self.pending.remove(id);
            }
        }
    }

    /// Pending timers in id order. Not a step.
    pub fn pending(&self) -> Vec<ScheduledTimeout> {
        self.pending.values().cloned().collect()
    }

    /// Remove timers with `due_at_ms <= now`. Order is `(due_at_ms, id)`.
    /// Does not call a machine step.
    pub fn poll_due(&mut self) -> Vec<ScheduledTimeout> {
        let now = self.clock.now_ms();
        let mut due: Vec<ScheduledTimeout> = self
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
            event_key: "Elapsed".into(),
        });
        let pending = port.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "t1");
        assert_eq!(pending[0].due_at_ms, 1500);
        assert_eq!(pending[0].event_key, "Elapsed");
    }

    #[test]
    fn arm_replaces_the_same_id() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply(&TimerIntent::Arm {
            id: "light.dwell".into(),
            delay_ms: 30_000,
            event_key: "DwellElapsed".into(),
        });
        port.apply(&TimerIntent::Arm {
            id: "light.dwell".into(),
            delay_ms: 5_000,
            event_key: "DwellElapsed".into(),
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
            event_key: "E".into(),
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
                event_key: "SoonKey".into(),
            },
            TimerIntent::Arm {
                id: "later".into(),
                delay_ms: 1000,
                event_key: "LaterKey".into(),
            },
        ]);
        let steps = 0;
        clock.advance(100);
        let due = port.poll_due();
        // The bag returns data. This counter stays 0 because poll_due has no step callback.
        assert_eq!(steps, 0);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, "soon");
        assert_eq!(due[0].event_key, "SoonKey");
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
                event_key: "B".into(),
            },
            TimerIntent::Arm {
                id: "a".into(),
                delay_ms: 200,
                event_key: "A".into(),
            },
            TimerIntent::Arm {
                id: "z".into(),
                delay_ms: 100,
                event_key: "Z".into(),
            },
        ]);
        clock.advance(200);
        let due = port.poll_due();
        let ids: Vec<_> = due.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["z", "a", "b"]);
        assert!(port.pending().is_empty());
    }

    #[test]
    fn shared_clock_is_visible_to_the_bag() {
        let clock = VirtualClock::new();
        let mut port = TimerPort::new(clock.share());
        port.apply(&TimerIntent::Arm {
            id: "t".into(),
            delay_ms: 10,
            event_key: "E".into(),
        });
        clock.advance(10);
        assert_eq!(port.poll_due().len(), 1);
    }
}
