//! Transition audit log. One cross-cutting sink: mode changes, entry, exit, refusal.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    Transition,
    Entry,
    Exit,
    Refusal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionRecord {
    pub kind: RecordKind,
    pub machine: String,
    pub from: Option<String>,
    pub event: Option<String>,
    pub to: Option<String>,
    pub detail: Option<String>,
}

impl TransitionRecord {
    pub fn format_line(&self) -> String {
        match self.kind {
            RecordKind::Transition => format!(
                "[{}] TRANSITION {} --({})--> {}",
                self.machine,
                self.from.as_deref().unwrap_or(""),
                self.event.as_deref().unwrap_or(""),
                self.to.as_deref().unwrap_or("")
            ),
            RecordKind::Entry => {
                let detail = match &self.detail {
                    Some(d) => format!(" ({d})"),
                    None => String::new(),
                };
                format!(
                    "[{}] ENTRY {}{detail}",
                    self.machine,
                    self.to.as_deref().unwrap_or("")
                )
            }
            RecordKind::Exit => {
                let detail = match &self.detail {
                    Some(d) => format!(" ({d})"),
                    None => String::new(),
                };
                format!(
                    "[{}] EXIT {}{detail}",
                    self.machine,
                    self.from.as_deref().unwrap_or("")
                )
            }
            RecordKind::Refusal => format!(
                "[{}] REFUSAL in {} event={}: {}",
                self.machine,
                self.from.as_deref().unwrap_or(""),
                self.event.as_deref().unwrap_or(""),
                self.detail.as_deref().unwrap_or("")
            ),
        }
    }
}

#[derive(Debug, Default)]
pub struct TransitionLog {
    records: Vec<TransitionRecord>,
}

impl TransitionLog {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn record_transition(&mut self, machine: &str, from: &str, event: &str, to: &str) {
        self.records.push(TransitionRecord {
            kind: RecordKind::Transition,
            machine: machine.to_string(),
            from: Some(from.to_string()),
            event: Some(event.to_string()),
            to: Some(to.to_string()),
            detail: None,
        });
    }

    pub fn record_entry(&mut self, machine: &str, state: &str, detail: Option<&str>) {
        self.records.push(TransitionRecord {
            kind: RecordKind::Entry,
            machine: machine.to_string(),
            from: None,
            event: None,
            to: Some(state.to_string()),
            detail: detail.map(str::to_string),
        });
    }

    pub fn record_exit(&mut self, machine: &str, state: &str, detail: Option<&str>) {
        self.records.push(TransitionRecord {
            kind: RecordKind::Exit,
            machine: machine.to_string(),
            from: Some(state.to_string()),
            event: None,
            to: None,
            detail: detail.map(str::to_string),
        });
    }

    pub fn record_refusal(&mut self, machine: &str, state: &str, event: &str, reason: &str) {
        self.records.push(TransitionRecord {
            kind: RecordKind::Refusal,
            machine: machine.to_string(),
            from: Some(state.to_string()),
            event: Some(event.to_string()),
            to: Some(state.to_string()),
            detail: Some(reason.to_string()),
        });
    }

    pub fn snapshot(&self) -> &[TransitionRecord] {
        &self.records
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }

    pub fn format_all(&self) -> String {
        self.records
            .iter()
            .map(TransitionRecord::format_line)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
