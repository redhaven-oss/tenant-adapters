//! What each scope may hold: the oracle's own record of each step that succeeded. A row of a
//! database that the record doesn't have, or a read that returns one, is a finding.

use std::collections::{BTreeMap, BTreeSet};

/// The tenants of the oracle. `""` is central: the calls of no tenant.
pub const TENANTS: [&str; 3] = ["acme", "globex", "initech"];
pub const SCOPES: [&str; 4] = ["", "acme", "globex", "initech"];
/// The events of the webhooks. An old call's event ends with ` (old)`: a prune deletes it.
pub const EVENTS: [&str; 3] = ["a", "b", "c"];

/// A call, as the oracle names it: its event, and whether it holds a job's error.
pub type Entry = (String, bool);

/// The calls of one scope: how many of each entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Calls {
    pub entries: BTreeMap<Entry, usize>,
}

impl Calls {
    pub fn receive(&mut self, event: String) {
        *self.entries.entry((event, false)).or_default() += 1;
    }

    /// Whether a call has the event.
    pub fn has(&self, event: &str) -> bool {
        self.entries.keys().any(|(of, _)| of == event)
    }

    /// Saves an error on each call, and how many there are.
    pub fn save_errors(&mut self) -> usize {
        let mut saved = BTreeMap::new();
        for ((event, _), count) in std::mem::take(&mut self.entries) {
            *saved.entry((event, true)).or_default() += count;
        }
        self.entries = saved;
        self.entries.values().sum()
    }

    /// Deletes each old call, and how many there were.
    pub fn prune(&mut self) -> usize {
        let old: Vec<Entry> = self
            .entries
            .keys()
            .filter(|(event, _)| event.ends_with(" (old)"))
            .cloned()
            .collect();
        old.iter()
            .map(|entry| self.entries.remove(entry).unwrap_or_default())
            .sum()
    }

    /// Each call as its event, then ` !` when it holds an error, in order, once for each call.
    pub fn seen(&self) -> Vec<String> {
        let mut seen = Vec::new();
        for ((event, error), count) in &self.entries {
            seen.extend(std::iter::repeat_n(named(event, *error), *count));
        }
        seen.sort_unstable();
        seen
    }
}

/// A call as the oracle names it.
pub fn named(event: &str, error: bool) -> String {
    if error {
        format!("{event} !")
    } else {
        event.to_owned()
    }
}

/// The calls of each scope.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub scopes: BTreeMap<&'static str, Calls>,
}

impl Record {
    pub fn of(&mut self, scope: &'static str) -> &mut Calls {
        self.scopes.entry(scope).or_default()
    }

    /// The facts that the databases must hold, as `facts::read` names them.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut facts = BTreeSet::new();
        for (scope, calls) in &self.scopes {
            for ((event, error), count) in &calls.entries {
                facts.insert(format!("{count} call {scope}/{}", named(event, *error)));
            }
        }
        facts
    }
}
