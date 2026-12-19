//! The steps of the oracle: work of one scope through Spatie's registrar and the adapter's models,
//! and Tenantry's delete of a tenant.

use std::collections::BTreeSet;
use std::fmt;

use redhaven_tenant_spatie_permission::{
    TenantPermission, TenantRegistrar, TenantRole, delete_model_assignments,
};
use redhaven_tenantry::{central, run, tenants};
use spatie_permission::{Identifier, Subject};

use super::facts::Facts;
use super::known::Finding;
use super::model::{ACCOUNTS, PERMISSIONS, ROLES, SCOPES, TENANTS};
use super::rng::Rng;
use crate::common::tenant_id;

/// A step, in the scope `scope`: `""` is central.
#[derive(Clone, Debug)]
pub enum Op {
    CreateRole(&'static str),
    CreatePermission(&'static str),
    GiveToRole(&'static str, &'static str),
    Assign(i64, &'static str),
    GiveDirect(i64, &'static str),
    RemoveRole(i64, &'static str),
    RevokeDirect(i64, &'static str),
    DeleteRole(&'static str),
    DeletePermission(&'static str),
    /// What the account has: its role names, its permission names, and a check of each name.
    Check(i64),
    /// Spatie's catalog of permission names.
    Catalog,
    /// The crate's `TenantPermission::names`: the scope's permission names.
    Names,
    /// The crate's `delete_model_assignments` of the account: its roles and its direct permissions
    /// in the scope.
    Unassign(i64),
    /// The key of a role of another scope, assigned to the account.
    AssignRoleOfAnother(i64, i64),
    /// The key of a permission of another scope, given to the account.
    GivePermissionOfAnother(i64, i64),
    /// The key of a role of another scope, found by its key.
    FindRoleOfAnother(i64),
    /// A role that another scope read, reloaded and deleted in this one.
    RoleModelOfAnother(&'static str, &'static str),
    /// Tenantry's `tenants::delete`, then a create of the same ID.
    DeleteTenant,
}

/// What a step must give: success, or an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    Ok,
    Err,
}

/// What a step returned: nothing, or what a read saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Nothing,
    Grants {
        roles: BTreeSet<String>,
        permissions: BTreeSet<String>,
        can: BTreeSet<String>,
    },
    Names(Vec<String>),
}

pub struct Step {
    pub scope: &'static str,
    pub op: Op,
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = if self.scope.is_empty() {
            "central"
        } else {
            self.scope
        };
        write!(formatter, "{:?} in {scope}", self.op)
    }
}

/// A random step. A step by a key of another scope needs a row of another scope, so without one
/// it is a check.
pub fn generate(rng: &mut Rng, facts: &Facts) -> Step {
    let scope = *rng.pick(&SCOPES);
    let role = *rng.pick(&ROLES);
    let permission = *rng.pick(&PERMISSIONS);
    let account = *rng.pick(&ACCOUNTS);
    let weights = [10, 10, 10, 10, 6, 4, 3, 3, 2, 20, 2, 4, 4, 4, 4, 3, 2, 1];
    let mut op = match rng.weighted(&weights) {
        0 => Op::CreateRole(role),
        1 => Op::CreatePermission(permission),
        2 => Op::GiveToRole(role, permission),
        3 => Op::Assign(account, role),
        4 => Op::GiveDirect(account, permission),
        5 => Op::RemoveRole(account, role),
        6 => Op::RevokeDirect(account, permission),
        7 => Op::DeleteRole(role),
        8 => Op::DeletePermission(permission),
        9 => Op::Check(account),
        10 => Op::Catalog,
        11 | 13 => {
            of_another(rng, scope, facts, &facts.roles).map_or(Op::Check(account), |key| match rng
                .below(2)
            {
                0 => Op::AssignRoleOfAnother(account, key),
                _ => Op::FindRoleOfAnother(key),
            })
        }
        12 => of_another(rng, scope, facts, &facts.permissions).map_or(Op::Check(account), |key| {
            Op::GivePermissionOfAnother(account, key)
        }),
        14 => {
            let others: Vec<&str> = SCOPES.into_iter().filter(|other| *other != scope).collect();
            Op::RoleModelOfAnother(rng.pick(&others), role)
        }
        15 => Op::Names,
        16 => Op::Unassign(account),
        _ => Op::DeleteTenant,
    };
    let scope = match op {
        Op::DeleteTenant if scope.is_empty() => *rng.pick(&TENANTS),
        _ => scope,
    };
    if matches!(op, Op::Catalog) && Finding::Catalog.is_open() {
        op = Op::Check(account);
    }

    Step { scope, op }
}

/// The key of a row of another scope, in the database of `scope`. With a database for each
/// tenant, the database of a scope holds no row of another, so there is none.
fn of_another(
    rng: &mut Rng,
    scope: &str,
    facts: &Facts,
    keys: &std::collections::BTreeMap<(String, String, String), i64>,
) -> Option<i64> {
    let database = facts.database_of(scope);
    let others: Vec<i64> = keys
        .iter()
        .filter(|((held_in, tenant, _), _)| *held_in == database && tenant != scope)
        .map(|(_, key)| *key)
        .collect();
    (!others.is_empty()).then(|| *rng.pick(&others))
}

async fn registrar() -> laravel::Result<laravel::container::Inject<TenantRegistrar>> {
    laravel::resolve::<TenantRegistrar>().await
}

fn account(id: i64) -> Subject {
    Subject::new("account", id, "web")
}

/// Runs `work` in `scope`, as Tenantry runs it.
async fn within<T>(
    scope: &'static str,
    work: impl Future<Output = laravel::Result<T>>,
) -> laravel::Result<T> {
    let work = Box::pin(work);
    if scope.is_empty() {
        Box::pin(central(|| work)).await
    } else {
        Box::pin(run(tenant_id(scope), || work)).await
    }
}

impl Step {
    pub async fn execute(&self) -> laravel::Result<Seen> {
        let scope = self.scope;
        match self.op.clone() {
            Op::RoleModelOfAnother(other, role) => {
                let read = within(other, async move {
                    registrar().await?.find_role(role, "web", None).await
                })
                .await;
                let Ok(found) = read else {
                    return Ok(Seen::Nothing);
                };
                within(scope, reuse(found)).await
            }
            Op::DeleteTenant => {
                tenants::delete(tenant_id(scope)).await?;
                let domain = format!("{scope}.test");
                tenants::create()
                    .id(tenant_id(scope))
                    .domain(&domain)
                    .await?;
                Ok(Seen::Nothing)
            }
            Op::Check(id) => within(scope, check(id)).await,
            op => within(scope, act(op)).await,
        }
    }
}

/// Does `op` in the scope that the work is in.
async fn act(op: Op) -> laravel::Result<Seen> {
    let registrar = registrar().await?;
    match op {
        Op::CreateRole(role) => {
            registrar.create_role(role, "web", None).await?;
        }
        Op::CreatePermission(permission) => {
            registrar.create_permission(permission, "web").await?;
        }
        Op::GiveToRole(role, permission) => {
            let found = registrar.find_role(role, "web", None).await?;
            registrar
                .role(&found)
                .await?
                .give_permission_to(permission)
                .await?;
        }
        Op::Assign(id, role) => {
            registrar.user(account(id))?.assign_role(role).await?;
        }
        Op::GiveDirect(id, permission) => {
            registrar
                .user(account(id))?
                .give_permission_to(permission)
                .await?;
        }
        Op::RemoveRole(id, role) => {
            registrar.user(account(id))?.remove_role(role).await?;
        }
        Op::RevokeDirect(id, permission) => {
            registrar
                .user(account(id))?
                .revoke_permission_to(permission)
                .await?;
        }
        Op::DeleteRole(role) => {
            let found = registrar.find_role(role, "web", None).await?;
            registrar.delete_role(&found).await?;
        }
        Op::DeletePermission(permission) => {
            let found = registrar.find_permission(permission, "web").await?;
            registrar.delete_permission(&found).await?;
        }
        Op::Catalog => {
            let names = registrar.cached_permission_names("web").await?;
            return Ok(Seen::Names(names));
        }
        Op::Names => {
            return Ok(Seen::Names(TenantPermission::names("web").await?));
        }
        Op::Unassign(id) => {
            delete_model_assignments("account", &id.to_string()).await?;
        }
        Op::AssignRoleOfAnother(id, key) => {
            let role = Identifier::Role {
                id: key,
                guard: "web".to_owned(),
            };
            registrar.user(account(id))?.assign_role(role).await?;
        }
        Op::GivePermissionOfAnother(id, key) => {
            let permission = Identifier::Permission {
                id: key,
                guard: "web".to_owned(),
            };
            registrar
                .user(account(id))?
                .give_permission_to(permission)
                .await?;
        }
        Op::FindRoleOfAnother(key) => {
            let found = registrar.find_role(key, "web", None).await?;
            return Ok(Seen::Names(vec![format!(
                "{}/{}",
                found.tenant_id, found.name
            )]));
        }
        Op::Check(_) | Op::RoleModelOfAnother(..) | Op::DeleteTenant => {
            unreachable!("`Step::execute` does {op:?} itself")
        }
    }
    Ok(Seen::Nothing)
}

/// Reloads `found`, a role of another scope, then deletes it. Each must fail or change nothing.
async fn reuse(found: TenantRole) -> laravel::Result<Seen> {
    let registrar = registrar().await?;
    let reloaded = registrar.role(&found).await;
    registrar.delete_role(&found).await?;
    match reloaded {
        Ok(reloaded) => Ok(Seen::Names(vec![format!(
            "{:?}",
            reloaded.models("account", None).await
        )])),
        Err(_) => Ok(Seen::Nothing),
    }
}

async fn check(id: i64) -> laravel::Result<Seen> {
    let registrar = registrar().await?;
    let user = registrar.user(account(id))?;
    let roles = user.get_role_names().await?.into_iter().collect();
    let permissions = user
        .get_all_permissions()
        .await?
        .iter()
        .map(|permission| permission.name.clone())
        .collect();
    let mut can = BTreeSet::new();
    for permission in PERMISSIONS {
        let allowed = match user.can(permission).await {
            Ok(allowed) => allowed,
            Err(error) if not_found(&error) => false,
            Err(error) => return Err(error),
        };
        if allowed {
            can.insert(permission.to_owned());
        }
    }
    for role in ROLES {
        let has = match user.has_role(role).await {
            Ok(has) => has,
            Err(error) if not_found(&error) => false,
            Err(error) => return Err(error),
        };
        if has {
            can.insert(format!("role {role}"));
        }
    }
    Ok(Seen::Grants {
        roles,
        permissions,
        can,
    })
}

fn not_found(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<spatie_permission::Error>(),
        Some(
            spatie_permission::Error::RoleDoesNotExist(..)
                | spatie_permission::Error::PermissionDoesNotExist(..)
        )
    )
}
