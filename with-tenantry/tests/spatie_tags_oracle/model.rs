//! What each scope may hold: the oracle's own record of each step that succeeded. A row of a
//! database that the record doesn't have, or a read that returns one, is a finding.

use std::collections::{BTreeMap, BTreeSet};

/// The tenants of the oracle. `""` is central: the tags of no tenant.
pub const TENANTS: [&str; 3] = ["acme", "globex", "initech"];
pub const SCOPES: [&str; 4] = ["", "acme", "globex", "initech"];
pub const NAMES: [&str; 3] = ["a", "b", "c"];
pub const TYPES: [Option<&str>; 4] = [None, None, Some("topic"), Some("place")];
/// The notes that tags are given to. Each tenant has notes of the same keys.
pub const NOTES: [i64; 2] = [1, 2];

/// A tag, as the oracle names it: its name, and its type.
pub type Tag = (&'static str, Option<&'static str>);

/// A tag as a read and a fact name it: `name`, or `name:type`.
pub fn label(name: &str, tag_type: Option<&str>) -> String {
    match tag_type {
        None => name.to_owned(),
        Some(tag_type) => format!("{name}:{tag_type}"),
    }
}

/// The tags of one scope, in their order, and the tags of each note.
#[derive(Clone, Debug, Default)]
pub struct Tags {
    pub order: Vec<Tag>,
    pub assignments: BTreeSet<(i64, Tag)>,
}

impl Tags {
    /// Creates each of `names` of the type that the scope lacks, after the others.
    pub fn ensure(&mut self, names: &[&'static str], tag_type: Option<&'static str>) {
        for &name in names {
            if !self.order.contains(&(name, tag_type)) {
                self.order.push((name, tag_type));
            }
        }
    }

    /// Takes the tags that `keep` refuses from the note.
    pub fn take(&mut self, note: i64, keep: impl Fn(Tag) -> bool) {
        self.assignments
            .retain(|&(of, tag)| of != note || keep(tag));
    }

    /// Gives the note each of `names` of the type.
    pub fn give(&mut self, note: i64, names: &[&'static str], tag_type: Option<&'static str>) {
        for &name in names {
            self.assignments.insert((note, (name, tag_type)));
        }
    }

    /// Each tag, in its order.
    pub fn seen(&self) -> Vec<String> {
        self.order
            .iter()
            .map(|&(name, tag_type)| label(name, tag_type))
            .collect()
    }

    /// The tags of the note, in the order of their labels.
    pub fn seen_of(&self, note: i64) -> Vec<String> {
        let mut seen: Vec<String> = self
            .assignments
            .iter()
            .filter(|(of, _)| *of == note)
            .map(|&(_, (name, tag_type))| label(name, tag_type))
            .collect();
        seen.sort_unstable();
        seen
    }

    /// The types of the tags, in order, once each.
    pub fn types(&self) -> Vec<String> {
        let types: BTreeSet<&str> = self
            .order
            .iter()
            .filter_map(|(_, tag_type)| *tag_type)
            .collect();
        types.into_iter().map(str::to_owned).collect()
    }
}

/// The tags of each scope.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub scopes: BTreeMap<&'static str, Tags>,
}

impl Record {
    pub fn of(&mut self, scope: &'static str) -> &mut Tags {
        self.scopes.entry(scope).or_default()
    }

    /// The facts that the databases must hold, as `facts::read` names them.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut facts = BTreeSet::new();
        for (scope, tags) in &self.scopes {
            for (place, &(name, tag_type)) in tags.order.iter().enumerate() {
                let label = label(name, tag_type);
                facts.insert(format!("1 tag {scope}/{label} #{}", place + 1));
            }
            for &(note, (name, tag_type)) in &tags.assignments {
                let label = label(name, tag_type);
                facts.insert(format!("1 assignment {scope}/{note}/{label}"));
            }
        }
        facts
    }
}
