//! The state of the receiver that checks nothing: the last value written under each key.
//! A reader takes the value under the greatest key.

use serde::Serialize;
use std::collections::BTreeMap;

/// The last write under one key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub value: i64,
    pub token: i64,
    pub seq: i64,
    /// The service the write came from, where the receiver could name it.
    pub writer: Option<String>,
}

/// What a reader sees: the greatest key and the value under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Reading {
    pub key: i64,
    pub value: i64,
}

/// The effect of one write on the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Effect {
    pub before: Option<Reading>,
    pub after: Reading,
    /// The value a reader sees became smaller.
    pub regressed: bool,
}

#[derive(Default)]
pub struct Store {
    entries: BTreeMap<i64, Entry>,
    writes: u64,
    regressions: u64,
}

impl Store {
    pub fn reader(&self) -> Option<Reading> {
        self.entries.last_key_value().map(|(key, entry)| Reading {
            key: *key,
            value: entry.value,
        })
    }

    /// The effect a write would have. The receiver records it before it applies the write.
    pub fn effect(&self, key: i64, value: i64) -> Effect {
        let before = self.reader();
        let after = match before {
            Some(reading) if reading.key > key => reading,
            _ => Reading { key, value },
        };
        Effect {
            before,
            after,
            regressed: before.is_some_and(|reading| after.value < reading.value),
        }
    }

    /// The last write under a key wins. Nothing is checked.
    pub fn write(&mut self, key: i64, entry: Entry) -> Effect {
        let effect = self.effect(key, entry.value);
        self.entries.insert(key, entry);
        self.writes += 1;
        self.regressions += u64::from(effect.regressed);
        effect
    }

    /// At most `count` entries in key order, from the key `from` on.
    pub fn page(&self, from: i64, count: usize) -> impl Iterator<Item = (&i64, &Entry)> {
        self.entries.range(from..).take(count)
    }

    pub fn keys(&self) -> usize {
        self.entries.len()
    }

    pub fn writes(&self) -> u64 {
        self.writes
    }

    pub fn regressions(&self) -> u64 {
        self.regressions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(value: i64) -> Entry {
        Entry {
            value,
            token: 1,
            seq: 1,
            writer: None,
        }
    }

    #[test]
    fn an_empty_store_shows_nothing() {
        assert_eq!(Store::default().reader(), None);
    }

    #[test]
    fn a_reader_takes_the_value_under_the_greatest_key() {
        let mut store = Store::default();
        store.write(2, entry(20));
        store.write(7, entry(70));
        store.write(5, entry(50));
        assert_eq!(store.reader(), Some(Reading { key: 7, value: 70 }));
    }

    #[test]
    fn a_write_under_a_smaller_key_does_not_reach_the_reader() {
        let mut store = Store::default();
        store.write(7, entry(70));
        let effect = store.write(5, entry(1));
        assert!(!effect.regressed);
        assert_eq!(effect.after, Reading { key: 7, value: 70 });
    }

    #[test]
    fn a_smaller_value_under_the_same_key_regresses() {
        let mut store = Store::default();
        store.write(0, entry(70));
        let effect = store.write(0, entry(60));
        assert!(effect.regressed);
        assert_eq!(store.reader(), Some(Reading { key: 0, value: 60 }));
        assert_eq!(store.regressions(), 1);
    }

    #[test]
    fn a_smaller_value_under_a_greater_key_regresses() {
        let mut store = Store::default();
        store.write(7, entry(70));
        assert!(store.write(8, entry(60)).regressed);
    }

    #[test]
    fn the_same_value_again_does_not_regress() {
        let mut store = Store::default();
        store.write(7, entry(70));
        assert!(!store.write(7, entry(70)).regressed);
        assert_eq!(store.writes(), 2);
        assert_eq!(store.keys(), 1);
    }

    #[test]
    fn the_effect_foretold_is_the_effect_of_the_write() {
        let mut store = Store::default();
        store.write(7, entry(70));
        let foretold = store.effect(9, 10);
        assert_eq!(store.write(9, entry(10)), foretold);
    }

    #[test]
    fn a_page_is_bounded_and_in_key_order() {
        let mut store = Store::default();
        for key in 1..=10 {
            store.write(key, entry(key * 10));
        }
        let keys: Vec<i64> = store.page(4, 3).map(|(key, _)| *key).collect();
        assert_eq!(keys, [4, 5, 6]);
    }
}
