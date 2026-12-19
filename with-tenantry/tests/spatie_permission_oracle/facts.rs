//! The rows of Spatie's tables in each database, read as facts that `model::Record::facts` names
//! the same way.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use redhaven_tenantry::{central, run};

use super::model::TENANTS;
use crate::common::{Mode, tenant_id};

/// The facts of each database, and the key of each role and each permission, by the database that
/// holds it, its scope, and its name. A key names a row of its own database alone. `""` is the
/// application's database.
#[derive(Debug, Default)]
pub struct Facts {
    pub mode: Option<Mode>,
    pub seen: BTreeSet<String>,
    pub roles: BTreeMap<(String, String, String), i64>,
    pub permissions: BTreeMap<(String, String, String), i64>,
}

impl Facts {
    /// The database that holds the rows of `scope`.
    pub fn database_of(&self, scope: &str) -> String {
        match self.mode {
            Some(Mode::DatabaseForEachTenant) => scope.to_owned(),
            _ => String::new(),
        }
    }
}

/// The rows of one database.
async fn rows_here() -> laravel::Result<[Vec<(i64, String, String)>; 2]> {
    let mut grants = [Vec::new(), Vec::new()];
    for (table, rows) in ["roles", "permissions"].into_iter().zip(&mut grants) {
        *rows = db::table(table)
            .select(["id", "tenant_id", "name"])
            .get()
            .await?;
    }
    Ok(grants)
}

async fn pivots_here() -> laravel::Result<[Vec<(i64, i64)>; 3]> {
    Ok([
        db::table("role_has_permissions")
            .select(["role_id", "permission_id"])
            .get()
            .await?,
        db::table("model_has_roles")
            .select(["model_id", "role_id"])
            .get()
            .await?,
        db::table("model_has_permissions")
            .select(["model_id", "permission_id"])
            .get()
            .await?,
    ])
}

async fn read_here() -> laravel::Result<([Vec<(i64, String, String)>; 2], [Vec<(i64, i64)>; 3])> {
    Ok((rows_here().await?, pivots_here().await?))
}

/// The facts of the database where `of` keeps its rows: `None` for the application's database.
async fn read_one(of: Option<&str>, into: &mut Facts) -> laravel::Result<()> {
    let ([roles, permissions], [role_permissions, assigned, direct]) = match of {
        None => central(read_here).await?,
        Some(tenant) => run(tenant_id(tenant), read_here).await?,
    };
    let named = |rows: &[(i64, String, String)]| -> BTreeMap<i64, String> {
        rows.iter()
            .map(|(id, tenant, name)| (*id, format!("{tenant}/{name}")))
            .collect()
    };
    let (role_names, permission_names) = (named(&roles), named(&permissions));
    let name = |names: &BTreeMap<i64, String>, id: i64| {
        names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("missing key {id}"))
    };
    let here = of.map_or(String::new(), |of| format!(" in the database of {of}"));
    for (kind, rows, keys) in [
        ("role", &roles, &mut into.roles),
        ("permission", &permissions, &mut into.permissions),
    ] {
        for (id, tenant, name) in rows {
            into.seen.insert(format!("{kind} {tenant}/{name}{here}"));
            let database = of.unwrap_or_default().to_owned();
            keys.insert((database, tenant.clone(), name.clone()), *id);
        }
    }
    for (role, permission) in role_permissions {
        let (role, permission) = (name(&role_names, role), name(&permission_names, permission));
        into.seen
            .insert(format!("role {role} has {permission}{here}"));
    }
    for (account, role) in assigned {
        into.seen.insert(format!(
            "account {account} has role {}{here}",
            name(&role_names, role)
        ));
    }
    for (account, permission) in direct {
        let permission = name(&permission_names, permission);
        into.seen.insert(format!(
            "account {account} has permission {permission}{here}"
        ));
    }
    Ok(())
}

/// The facts of each database of the deployment. With a database for each tenant, a fact of a
/// tenant's database names it, and `same_place` takes the name off a row of the right tenant.
pub async fn read(mode: Mode) -> laravel::Result<Facts> {
    let mut facts = Facts {
        mode: Some(mode),
        ..Facts::default()
    };
    read_one(None, &mut facts).await?;
    if mode == Mode::DatabaseForEachTenant {
        for tenant in TENANTS {
            read_one(Some(tenant), &mut facts).await?;
        }
    }
    facts.seen = facts.seen.into_iter().map(same_place).collect();
    Ok(facts)
}

/// A fact of a tenant's own database, with its rows of that tenant alone, as the record names it.
fn same_place(fact: String) -> String {
    let Some((what, database)) = fact.rsplit_once(" in the database of ") else {
        return fact;
    };
    let tenants: BTreeSet<&str> = what
        .split_whitespace()
        .filter_map(|word| word.split_once('/').map(|(tenant, _)| tenant))
        .collect();
    if tenants.len() == 1 && tenants.contains(database) {
        return what.to_owned();
    }
    fact
}
