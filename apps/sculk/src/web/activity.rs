//! A bounded journal of operational outcomes. Free-form output and request bodies
//! never enter this journal, including output from administrative commands.
use serde::Serialize;
use std::{collections::VecDeque, sync::Mutex};

const CAPACITY: usize = 128;

#[derive(Clone, Copy, Serialize)]
pub(super) struct Entry {
    id: u64,
    time: Option<u64>,
    level: &'static str,
    event: &'static str,
    outcome: &'static str,
}

#[derive(Default)]
pub(super) struct Activity {
    entries: Mutex<VecDeque<Entry>>,
}

impl Activity {
    pub(super) fn record(&self, level: &'static str, event: &'static str, outcome: &'static str) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        let id = entries.back().map_or(1, |last| last.id.saturating_add(1));
        if entries.len() == CAPACITY {
            entries.pop_front();
        }
        entries.push_back(Entry {
            id,
            time: super::timestamp(),
            level,
            event,
            outcome,
        });
    }

    pub(super) fn since(&self, after: u64) -> Vec<Entry> {
        self.entries.lock().map_or_else(
            |_| Vec::new(),
            |entries| {
                entries
                    .iter()
                    .filter(|entry| entry.id > after)
                    .copied()
                    .collect()
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_is_bounded_and_cursors_are_monotonic() {
        let history = Activity::default();
        for _ in 0..(CAPACITY + 5) {
            history.record("info", "test", "passed");
        }
        let entries = history.since(0);
        assert_eq!(entries.len(), CAPACITY);
        assert_eq!(entries[0].id, 6);
        assert_eq!(history.since((CAPACITY + 3) as u64).len(), 2);
    }
}
