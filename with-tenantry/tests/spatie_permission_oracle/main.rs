//! The cross-tenant oracle of `redhaven-tenant-spatie-permission`: random work of three tenants
//! and central, with Tenantry in each of its two modes. After each step, the oracle compares the
//! rows of each database, and what the step read, with its own record of what each scope holds.
//! The right result of a step is the rows of its own scope, or an error.
//!
//! A step can create, give, assign, remove, and delete roles and permissions by name; reach a role
//! or a permission of another scope by its key, or by its model; read what an account has; and
//! delete a tenant with `tenants::delete`, which must leave no row of the tenant.
//!
//! Each run has the same seed and the same steps. For another run, set
//! `TENANT_ADAPTERS_ORACLE_SEED`, and `TENANT_ADAPTERS_ORACLE_STEPS` for the steps of each mode:
//!
//! ```sh
//! TENANT_ADAPTERS_ORACLE_SEED=7 TENANT_ADAPTERS_ORACLE_STEPS=1000 \
//!   cargo test -p redhaven-tenant-adapters-with-tenantry --test spatie_permission_oracle
//! ```
//!
//! A failure prints both, the step, and the steps before it. [`known`] lists the open findings,
//! whose forms the oracle leaves out.

#[path = "../common/mod.rs"]
mod common;
mod facts;
mod known;
mod model;
#[path = "../oracle/rng.rs"]
mod rng;
mod work;

use std::collections::BTreeSet;
use std::time::Instant;

use redhaven_tenantry::tenants;

use self::common::{Deployment, MODES, Mode, tenant_id};
use self::model::{Grants, Record, TENANTS};
use self::rng::Run;
use self::work::{Expect, Op, Seen, Step};

/// What `step` must give, and the record after it, from the record before it.
fn expected(step: &Step, record: &mut Record) -> (Expect, Option<Seen>) {
    let grants = record.of(step.scope);
    let expect = |ok: bool| if ok { Expect::Ok } else { Expect::Err };
    match step.op {
        Op::CreateRole(role) => (expect(grants.roles.insert(role)), None),
        Op::CreatePermission(permission) => (expect(grants.permissions.insert(permission)), None),
        Op::GiveToRole(role, permission) => {
            let ok = grants.roles.contains(role) && grants.permissions.contains(permission);
            if ok {
                grants.role_permissions.insert((role, permission));
            }
            (expect(ok), None)
        }
        Op::Assign(account, role) => {
            let ok = grants.roles.contains(role);
            if ok {
                grants.assigned.insert((account, role));
            }
            (expect(ok), None)
        }
        Op::GiveDirect(account, permission) => {
            let ok = grants.permissions.contains(permission);
            if ok {
                grants.direct.insert((account, permission));
            }
            (expect(ok), None)
        }
        Op::RemoveRole(account, role) => {
            let ok = grants.roles.contains(role);
            grants.assigned.remove(&(account, role));
            (expect(ok), None)
        }
        Op::RevokeDirect(account, permission) => {
            let ok = grants.permissions.contains(permission);
            grants.direct.remove(&(account, permission));
            (expect(ok), None)
        }
        Op::DeleteRole(role) => {
            let ok = grants.roles.contains(role);
            grants.delete_role(role);
            (expect(ok), None)
        }
        Op::DeletePermission(permission) => {
            let ok = grants.permissions.contains(permission);
            grants.delete_permission(permission);
            (expect(ok), None)
        }
        Op::Check(account) => (Expect::Ok, Some(seen(grants, account))),
        Op::Catalog | Op::Names => {
            let names = grants
                .permissions
                .iter()
                .map(|name| (*name).to_owned())
                .collect();
            (Expect::Ok, Some(Seen::Names(names)))
        }
        Op::Unassign(account) => {
            grants.assigned.retain(|(of, _)| *of != account);
            grants.direct.retain(|(of, _)| *of != account);
            (Expect::Ok, None)
        }
        Op::AssignRoleOfAnother(..)
        | Op::GivePermissionOfAnother(..)
        | Op::FindRoleOfAnother(_) => (Expect::Err, None),
        Op::RoleModelOfAnother(..) => (Expect::Ok, Some(Seen::Nothing)),
        Op::DeleteTenant => {
            *grants = Grants::default();
            (Expect::Ok, None)
        }
    }
}

/// What a check of `account` must read in a scope of `grants`.
fn seen(grants: &Grants, account: i64) -> Seen {
    let owned = |names: BTreeSet<&str>| names.into_iter().map(str::to_owned).collect();
    let roles: BTreeSet<String> = owned(grants.roles_of(account));
    let permissions: BTreeSet<String> = owned(grants.permissions_of(account));
    let mut can = permissions.clone();
    can.extend(roles.iter().map(|role| format!("role {role}")));
    Seen::Grants {
        roles,
        permissions,
        can,
    }
}

/// What makes a step a finding, if anything does.
fn verdict(
    expect: Expect,
    must_see: Option<&Seen>,
    result: &laravel::Result<Seen>,
    record: &Record,
    facts: &facts::Facts,
) -> Option<String> {
    match (expect, result) {
        (Expect::Ok, Err(error)) => return Some(format!("it failed: {error}")),
        (Expect::Err, Ok(seen)) => return Some(format!("it succeeded, and read {seen:?}")),
        _ => {}
    }
    if let (Some(must_see), Ok(seen)) = (must_see, result)
        && seen != must_see
    {
        return Some(format!("it read {seen:?}, not {must_see:?}"));
    }
    let expected = record.facts();
    let extra: Vec<_> = facts.seen.difference(&expected).collect();
    let missing: Vec<_> = expected.difference(&facts.seen).collect();
    if extra.is_empty() && missing.is_empty() {
        return None;
    }
    Some(format!(
        "the databases hold rows that the record doesn't: {extra:?}, and lack rows that it has: \
         {missing:?}"
    ))
}

async fn create_tenants() -> laravel::Result<()> {
    for tenant in TENANTS {
        let domain = format!("{tenant}.test");
        tenants::create()
            .id(tenant_id(tenant))
            .domain(&domain)
            .await?;
    }
    Ok(())
}

async fn random(mode: Mode) -> laravel::Result<()> {
    let run = Run::from_env();
    let mut rng = run.rng(&format!("spatie_permission {mode:?}"));
    create_tenants().await?;
    let started = Instant::now();
    let mut record = Record::default();
    let mut history: Vec<String> = Vec::new();
    let (mut ok, mut err) = (0, 0);
    for index in 0..run.steps {
        let before = Box::pin(facts::read(mode)).await?;
        let step = work::generate(&mut rng, &before);
        let (expect, must_see) = expected(&step, &mut record);
        let result = Box::pin(step.execute()).await;
        if result.is_ok() {
            ok += 1;
        } else {
            err += 1;
        }
        let after = Box::pin(facts::read(mode)).await?;
        if let Some(finding) = verdict(expect, must_see.as_ref(), &result, &record, &after) {
            let last: Vec<_> = history.iter().rev().take(12).rev().cloned().collect();
            panic!(
                "{run}, in {mode:?}: step {index}, {step}: {finding}\n  The steps before it:\n    {}",
                last.join("\n    ")
            );
        }
        history.push(format!(
            "{index}: {step} -> {}",
            if result.is_ok() { "ok" } else { "error" }
        ));
    }
    println!(
        "spatie_permission in {mode:?}, {run}: {ok} steps succeeded and {err} failed, in {:.1?}",
        started.elapsed()
    );
    Ok(())
}

#[laravel::test]
async fn random_work_of_spatie_s_registrar_stays_in_its_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("sp_oracle", mode);
        deployment
            .run(deployment.app(|app| app), async || random(mode).await)
            .await;
    }
}
