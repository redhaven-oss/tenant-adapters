//! What each scope may hold: the oracle's own record of each step that succeeded. A row of the
//! database, or a file of the disk, that the record doesn't have, or a read that returns one, is a
//! finding.

use std::collections::{BTreeMap, BTreeSet};

/// The tenants of the oracle. `""` is central: the media of no tenant.
pub const TENANTS: [&str; 3] = ["acme", "globex", "initech"];
pub const SCOPES: [&str; 4] = ["", "acme", "globex", "initech"];
pub const NAMES: [&str; 3] = ["a.txt", "b.txt", "c.txt"];
pub const OWNERS: [i64; 2] = [1, 2];

/// The media of one scope: how many items of each owner have each file name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    pub items: BTreeMap<(i64, &'static str), usize>,
}

impl Media {
    pub fn add(&mut self, owner: i64, name: &'static str) {
        *self.items.entry((owner, name)).or_default() += 1;
    }

    /// Removes one item of `owner` named `name`, and whether there was one.
    pub fn remove(&mut self, owner: i64, name: &'static str) -> bool {
        let Some(count) = self.items.get_mut(&(owner, name)) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.items.remove(&(owner, name));
        }
        true
    }

    /// The file names of `owner`'s items, in order, once for each item.
    pub fn names_of(&self, owner: i64) -> Vec<String> {
        let mut names = Vec::new();
        for ((of, name), count) in &self.items {
            if *of == owner {
                names.extend(std::iter::repeat_n((*name).to_owned(), *count));
            }
        }
        names
    }

    /// Each item as `owner/name`, in order, once for each item.
    pub fn all(&self) -> Vec<String> {
        let mut all = Vec::new();
        for ((owner, name), count) in &self.items {
            all.extend(std::iter::repeat_n(format!("{owner}/{name}"), *count));
        }
        all
    }
}

/// The media of each scope.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub scopes: BTreeMap<&'static str, Media>,
}

impl Record {
    pub fn of(&mut self, scope: &'static str) -> &mut Media {
        self.scopes.entry(scope).or_default()
    }

    /// The facts that the databases and the disk must hold, as `facts::read` names them: each
    /// row, and the file of each row in its scope's directory.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut facts = BTreeSet::new();
        for (scope, media) in &self.scopes {
            for ((owner, name), count) in &media.items {
                facts.insert(format!("{count} media {scope}/{owner}/{name}"));
                facts.insert(format!("{count} file {scope}/{owner}/{name} in {scope:?}"));
            }
        }
        facts
    }
}
