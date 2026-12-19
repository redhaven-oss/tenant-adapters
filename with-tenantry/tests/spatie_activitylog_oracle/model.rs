//! What each scope may hold: the oracle's own record of each step that succeeded. A row of a
//! database that the record doesn't have, or a read that returns one, is a finding.

use std::collections::{BTreeMap, BTreeSet};

/// The tenants of the oracle. `""` is central: the activities of no tenant.
pub const TENANTS: [&str; 3] = ["acme", "globex", "initech"];
pub const SCOPES: [&str; 4] = ["", "acme", "globex", "initech"];
pub const NAMES: [&str; 3] = ["a", "b", "c"];
/// The notes that activities are logged on. A post's activities have the subject `0`.
pub const SUBJECTS: [i64; 2] = [1, 2];

/// An activity, as the oracle names it: its subject, and its description. An old activity's
/// description ends with ` (old)`: a clean deletes it.
pub type Entry = (i64, String);

/// The activities of one scope: how many of each entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activities {
    pub entries: BTreeMap<Entry, usize>,
}

impl Activities {
    pub fn log(&mut self, subject: i64, description: String) {
        *self.entries.entry((subject, description)).or_default() += 1;
    }

    /// Deletes each old activity, and how many there were.
    pub fn clean(&mut self) -> usize {
        let old: Vec<Entry> = self
            .entries
            .keys()
            .filter(|(_, description)| description.ends_with(" (old)"))
            .cloned()
            .collect();
        old.iter()
            .map(|entry| self.entries.remove(entry).unwrap_or_default())
            .sum()
    }

    /// Each activity as `subject/description`, in order, once for each activity, of `subject`
    /// alone when it names one.
    pub fn seen(&self, subject: Option<i64>) -> Vec<String> {
        let mut seen = Vec::new();
        for ((of, description), count) in &self.entries {
            if subject.is_none_or(|subject| subject == *of) {
                seen.extend(std::iter::repeat_n(format!("{of}/{description}"), *count));
            }
        }
        seen
    }
}

/// The activities of each scope.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub scopes: BTreeMap<&'static str, Activities>,
}

impl Record {
    pub fn of(&mut self, scope: &'static str) -> &mut Activities {
        self.scopes.entry(scope).or_default()
    }

    /// The facts that the databases must hold, as `facts::read` names them.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut facts = BTreeSet::new();
        for (scope, activities) in &self.scopes {
            for ((subject, description), count) in &activities.entries {
                facts.insert(format!("{count} activity {scope}/{subject}/{description}"));
            }
        }
        facts
    }
}
