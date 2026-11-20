//! List-shaped recording bag for in-memory domain ports.
//!
//! Vignettes own a `RecordingBag<TheirOp>`. There is no port trait and no
//! inheritance. A product pastes the bag, or replaces `record` with a real write.

#[derive(Debug, Clone)]
pub struct RecordingBag<T> {
    items: Vec<T>,
}

impl<T> Default for RecordingBag<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> RecordingBag<T> {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn record(&mut self, item: T) {
        self.items.push(item);
    }

    pub fn items(&self) -> &[T] {
        &self.items
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}
