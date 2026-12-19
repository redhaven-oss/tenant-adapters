//! What each scope may hold: the oracle's own record of each step that succeeded. A row of the
//! database that the record doesn't have, or a read that returns one, is a finding.

use std::collections::{BTreeMap, BTreeSet};

/// The tenants of the oracle. `""` is central: the rows of no tenant.
pub const TENANTS: [&str; 3] = ["acme", "globex", "initech"];
pub const SCOPES: [&str; 4] = ["", "acme", "globex", "initech"];
pub const ROLES: [&str; 3] = ["admin", "editor", "viewer"];
pub const PERMISSIONS: [&str; 3] = ["edit", "publish", "delete"];
pub const ACCOUNTS: [i64; 3] = [1, 2, 3];

/// The grants of one scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grants {
    pub roles: BTreeSet<&'static str>,
    pub permissions: BTreeSet<&'static str>,
    pub role_permissions: BTreeSet<(&'static str, &'static str)>,
    pub assigned: BTreeSet<(i64, &'static str)>,
    pub direct: BTreeSet<(i64, &'static str)>,
}

impl Grants {
    /// The role names of `account`.
    pub fn roles_of(&self, account: i64) -> BTreeSet<&'static str> {
        let of = self.assigned.iter().filter(|(of, _)| *of == account);
        of.map(|(_, role)| *role).collect()
    }

    /// Each permission of `account`: its own, and those of its roles.
    pub fn permissions_of(&self, account: i64) -> BTreeSet<&'static str> {
        let roles = self.roles_of(account);
        let direct = self.direct.iter().filter(|(of, _)| *of == account);
        let through = self
            .role_permissions
            .iter()
            .filter(|(role, _)| roles.contains(role));
        direct
            .map(|(_, permission)| *permission)
            .chain(through.map(|(_, permission)| *permission))
            .collect()
    }

    pub fn delete_role(&mut self, role: &str) {
        self.roles.remove(role);
        self.role_permissions.retain(|(of, _)| *of != role);
        self.assigned.retain(|(_, of)| *of != role);
    }

    pub fn delete_permission(&mut self, permission: &str) {
        self.permissions.remove(permission);
        self.role_permissions.retain(|(_, of)| *of != permission);
        self.direct.retain(|(_, of)| *of != permission);
    }
}

/// The grants of each scope.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub scopes: BTreeMap<&'static str, Grants>,
}

impl Record {
    pub fn of(&mut self, scope: &'static str) -> &mut Grants {
        self.scopes.entry(scope).or_default()
    }

    /// The facts that the databases must hold, as `facts::Fact` names them.
    pub fn facts(&self) -> BTreeSet<String> {
        let mut facts = BTreeSet::new();
        for (scope, grants) in &self.scopes {
            for role in &grants.roles {
                facts.insert(format!("role {scope}/{role}"));
            }
            for permission in &grants.permissions {
                facts.insert(format!("permission {scope}/{permission}"));
            }
            for (role, permission) in &grants.role_permissions {
                facts.insert(format!("role {scope}/{role} has {scope}/{permission}"));
            }
            for (account, role) in &grants.assigned {
                facts.insert(format!("account {account} has role {scope}/{role}"));
            }
            for (account, permission) in &grants.direct {
                facts.insert(format!(
                    "account {account} has permission {scope}/{permission}"
                ));
            }
        }
        facts
    }
}
