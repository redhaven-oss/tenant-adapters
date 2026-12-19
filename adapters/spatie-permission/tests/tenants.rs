//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use redhaven_tenant::{Current, Tenancy};
use redhaven_tenant_spatie_permission::{Error, TenantRole, TenantTeamRole};
use spatie_permission::{GrantModel, PermissionAttached, PermissionModel, RoleModel};

redhaven_tenant::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Gives the account `1` the role `name`, which has the permission `edit articles`, with the work
/// in `scope`.
async fn grant_in(scope: Current, name: &str) -> laravel::Result<()> {
    redhaven_tenant::enter(scope, async {
        let registrar = registrar::<TenantRole>().await?;
        let permission = registrar
            .find_or_create_permission("edit articles", "web")
            .await?;
        let role = registrar.find_or_create_role(name, "web", None).await?;
        registrar
            .role(&role)
            .await?
            .give_permission_to(permission.identifier())
            .await?;
        registrar.user(account(1))?.assign_role(name).await
    })
    .await
}

/// What the account `1` has, with the work in `scope`: its role names, and whether it may edit
/// articles.
async fn seen_in(scope: Current) -> laravel::Result<(Vec<String>, bool)> {
    redhaven_tenant::enter(scope, async {
        let registrar = registrar::<TenantRole>().await?;
        let user = registrar.user(account(1))?;
        Ok((
            user.get_role_names().await?,
            user.can("edit articles").await?,
        ))
    })
    .await
}

/// Deletes the rows of the tenant `id` from each tenant table, as a tenancy package does on
/// `tenants::delete`.
async fn delete_tenant(id: &str) -> laravel::Result<()> {
    for table in redhaven_tenant::tenant_tables() {
        db::table(table.table())
            .filter(db::col(table.column()).eq(id))
            .delete()
            .await?;
    }
    Ok(())
}

fn none() -> (Vec<String>, bool) {
    (Vec::new(), false)
}

#[test]
fn the_tenancy_package_finds_roles_and_permissions_and_their_tenant_column() {
    let mut tables: Vec<_> = redhaven_tenant::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();
    tables.sort_unstable();

    assert_eq!(
        tables,
        [("permissions", "tenant_id"), ("roles", "tenant_id")]
    );
    assert_eq!(
        redhaven_tenant::tenancy().map(Tenancy::name),
        Some("tenant-adapters-tests")
    );
}

#[laravel::test(app = common::create)]
async fn two_tenants_have_two_roles_and_permissions_of_one_name() -> laravel::Result<()> {
    grant_in(tenant("acme"), "admin").await?;
    grant_in(tenant("globex"), "admin").await?;

    assert_eq!(
        rows("roles").await?,
        [row("acme", "admin"), row("globex", "admin")]
    );
    assert_eq!(
        rows("permissions").await?,
        [row("acme", "edit articles"), row("globex", "edit articles")]
    );
    let admin = (vec!["admin".to_owned()], true);
    assert_eq!(seen_in(tenant("acme")).await?, admin);
    assert_eq!(seen_in(tenant("globex")).await?, admin);
    assert_eq!(count("role_has_permissions").await?, 2);
    assert_eq!(count("model_has_roles").await?, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_never_sees_the_roles_and_permissions_of_another() -> laravel::Result<()> {
    grant_in(tenant("acme"), "admin").await?;

    assert_eq!(seen_in(tenant("globex")).await?, none());
    assert_eq!(seen_in(Current::Central).await?, none());
    let found = redhaven_tenant::enter(tenant("globex"), async {
        let registrar = registrar::<TenantRole>().await?;
        let user = registrar.user(account(1))?;
        Ok::<_, laravel::Error>([
            registrar.find_role("admin", "web", None).await.err(),
            registrar
                .find_permission("edit articles", "web")
                .await
                .err(),
            user.assign_role("admin").await.err(),
            user.give_permission_to("edit articles").await.err(),
        ])
    })
    .await?;

    for error in found {
        let error = error.expect("globex finds no role and no permission of acme");
        assert!(does_not_exist(&error), "{error}");
    }
    assert_eq!(count("model_has_roles").await?, 1);
    assert_eq!(count("model_has_permissions").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_never_reaches_a_role_or_permission_of_another_by_its_key() -> laravel::Result<()>
{
    let (role, permission) = redhaven_tenant::enter(tenant("acme"), async {
        let registrar = registrar::<TenantRole>().await?;
        let role = registrar.create_role("admin", "web", None).await?;
        let permission = registrar.create_permission("edit articles", "web").await?;
        Ok::<_, laravel::Error>((role, permission))
    })
    .await?;

    let refused = redhaven_tenant::enter(tenant("globex"), async {
        let registrar = registrar::<TenantRole>().await?;
        let user = registrar.user(account(1))?;
        Ok::<_, laravel::Error>([
            registrar.role(&role).await.err(),
            user.assign_role(role.identifier()).await.err(),
            user.give_permission_to(permission.identifier()).await.err(),
            registrar
                .find_role(role.grant_key(), "web", None)
                .await
                .err(),
        ])
    })
    .await?;
    let deleted = redhaven_tenant::enter(tenant("globex"), async {
        let registrar = registrar::<TenantRole>().await?;
        registrar.delete_role(&role).await?;
        registrar.delete_permission(&permission).await
    })
    .await;

    for error in refused {
        assert!(error.is_some(), "globex reaches a row of acme");
    }
    deleted?;
    assert_eq!(rows("roles").await?, [row("acme", "admin")]);
    assert_eq!(rows("permissions").await?, [row("acme", "edit articles")]);
    assert_eq!(count("model_has_roles").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_role_that_one_tenant_read_has_no_key_in_another() -> laravel::Result<()> {
    let role = redhaven_tenant::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .create_role("admin", "web", None)
            .await
    })
    .await?;
    let (in_acme, in_globex, in_central) = (
        redhaven_tenant::enter(tenant("acme"), async { role.grant_key() }).await,
        redhaven_tenant::enter(tenant("globex"), async { role.grant_key() }).await,
        redhaven_tenant::enter(Current::Central, async { role.grant_key() }).await,
    );
    let outside = redhaven_tenant::enter(Current::Outside, async { role.grant_key() }).await;

    assert_eq!(in_acme, role.id);
    for key in [in_globex, in_central, outside] {
        assert_eq!(key, i64::MIN);
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn central_has_the_rows_of_no_tenant() -> laravel::Result<()> {
    grant_in(Current::Central, "operator").await?;
    grant_in(tenant("acme"), "admin").await?;

    assert_eq!(
        rows("roles").await?,
        [row("", "operator"), row("acme", "admin")]
    );
    assert_eq!(
        seen_in(Current::Central).await?,
        (vec!["operator".to_owned()], true)
    );
    assert_eq!(
        seen_in(tenant("acme")).await?,
        (vec!["admin".to_owned()], true)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn with_a_tenancy_package_work_outside_every_scope_is_refused_and_sees_nothing()
-> laravel::Result<()> {
    grant_in(Current::Central, "operator").await?;

    let work = async {
        let registrar = registrar::<TenantRole>().await?;
        let user = registrar.user(account(1))?;
        Ok::<_, laravel::Error>((
            registrar.create_role("admin", "web", None).await.err(),
            registrar
                .create_permission("edit articles", "web")
                .await
                .err(),
            user.get_role_names().await?,
            user.can("edit articles").await?,
        ))
    };
    let (role, permission, names, can) = redhaven_tenant::enter(Current::Outside, work).await?;

    for error in [role, permission] {
        let error = error.expect("the create is refused");
        assert!(matches!(adapter(&error), Error::Outside), "{error}");
    }
    assert_eq!((names, can), none());
    assert_eq!(rows("roles").await?, [row("", "operator")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_has_1_to_63_characters() -> laravel::Result<()> {
    let longest = "a".repeat(63);
    grant_in(tenant(&longest), "admin").await?;

    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let created = redhaven_tenant::enter(tenant(&id), async {
            registrar::<TenantRole>()
                .await?
                .create_role("admin", "web", None)
                .await
        })
        .await;

        let error = created.expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), Error::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
        assert_eq!(seen_in(tenant(&id)).await?, none());
    }
    assert_eq!(
        seen_in(tenant(&longest)).await?,
        (vec!["admin".to_owned()], true)
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_tenant_s_rows_removes_its_assignments_and_keeps_the_others()
-> laravel::Result<()> {
    grant_in(Current::Central, "operator").await?;
    grant_in(tenant("acme"), "admin").await?;
    grant_in(tenant("globex"), "admin").await?;
    redhaven_tenant::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .user(account(2))?
            .give_permission_to("edit articles")
            .await
    })
    .await?;

    delete_tenant("acme").await?;

    assert_eq!(
        rows("roles").await?,
        [row("", "operator"), row("globex", "admin")]
    );
    assert_eq!(
        rows("permissions").await?,
        [row("", "edit articles"), row("globex", "edit articles")]
    );
    assert_eq!(count("role_has_permissions").await?, 2);
    assert_eq!(count("model_has_roles").await?, 2);
    assert_eq!(count("model_has_permissions").await?, 0);
    assert_eq!(seen_in(tenant("acme")).await?, none());
    assert_eq!(
        seen_in(tenant("globex")).await?,
        (vec!["admin".to_owned()], true)
    );
    Ok(())
}

#[laravel::test(app = common::create_with_teams)]
async fn two_tenants_have_two_teams_of_one_key() -> laravel::Result<()> {
    for id in ["acme", "globex"] {
        redhaven_tenant::enter(tenant(id), async {
            let registrar = registrar::<TenantTeamRole>().await?;
            registrar.create_role("editor", "web", Some("1")).await?;
            registrar.create_role("member", "web", None).await?;
            let user = registrar.user(account(1).for_team(1))?;
            user.assign_roles(["editor", "member"]).await
        })
        .await?;
    }
    delete_tenant("globex").await?;

    let seen = redhaven_tenant::enter(tenant("acme"), async {
        let registrar = registrar::<TenantTeamRole>().await?;
        let names = registrar
            .user(account(1).for_team(1))?
            .get_role_names()
            .await?;
        let elsewhere = registrar
            .user(account(1).for_team(2))?
            .get_role_names()
            .await?;
        Ok::<_, laravel::Error>((names, elsewhere))
    })
    .await?;
    let in_globex = redhaven_tenant::enter(tenant("globex"), async {
        let registrar = registrar::<TenantTeamRole>().await?;
        registrar
            .user(account(1).for_team(1))?
            .get_role_names()
            .await
    })
    .await?;

    assert_eq!(seen.0, ["editor", "member"]);
    assert_eq!(seen.1, Vec::<String>::new());
    assert_eq!(in_globex, Vec::<String>::new());
    assert_eq!(
        rows("roles").await?,
        [row("acme", "editor"), row("acme", "member")]
    );
    assert_eq!(count("model_has_roles").await?, 2);
    Ok(())
}

/// MySQL and MariaDB compare text without case by default. The tenant column compares it exactly,
/// as PostgreSQL and SQLite do, so `acme` and `Acme` are two tenants.
#[laravel::test(app = common::create)]
async fn two_tenants_whose_ids_differ_in_case_have_two_roles() -> laravel::Result<()> {
    redhaven_tenant::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .create_role("admin", "web", None)
            .await
    })
    .await?;

    let found = redhaven_tenant::enter(tenant("Acme"), async {
        let registrar = registrar::<TenantRole>().await?;
        let found = registrar.find_role("admin", "web", None).await;
        registrar.create_role("admin", "web", None).await?;
        Ok::<_, laravel::Error>(found)
    })
    .await?;

    assert!(found.is_err_and(|error| does_not_exist(&error)));
    let mut roles = rows("roles").await?;
    roles.sort();
    assert_eq!(roles, [row("Acme", "admin"), row("acme", "admin")]);
    Ok(())
}

fn with_teams_and_events() -> laravel::foundation::Application {
    common::with_teams()
        .with_env("PERMISSION_EVENTS", "true")
        .refresh_database()
        .create()
}

/// Spatie's events name the team of a role whose permissions change. A role of no team has none.
#[laravel::test(app = with_teams_and_events)]
async fn a_change_to_a_team_s_role_names_its_team() -> laravel::Result<()> {
    let events = laravel::event::fake();
    redhaven_tenant::enter(tenant("acme"), async {
        let registrar = registrar::<TenantTeamRole>().await?;
        let editor = registrar.create_role("editor", "web", Some("7")).await?;
        let member = registrar.create_role("member", "web", None).await?;
        registrar.create_permission("edit", "web").await?;
        for role in [&editor, &member] {
            registrar
                .role(role)
                .await?
                .give_permission_to("edit")
                .await?;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;

    events
        .assert_dispatched_times::<PermissionAttached>(2)
        .assert_dispatched_where::<PermissionAttached>(|event| {
            event.subject.team_id.as_deref() == Some("7")
        })
        .assert_dispatched_where::<PermissionAttached>(|event| event.subject.team_id.is_none());
    Ok(())
}

/// Spatie keeps one catalog of permission names for every tenant, under one cache key. The
/// catalog that one tenant reads first is the one the others read. It is in the README's Upstream
/// limits. This test fails once Spatie keeps a catalog for each tenant: then remove the limit.
#[laravel::test(app = common::create)]
async fn spatie_s_catalog_of_permission_names_is_one_for_every_tenant() -> laravel::Result<()> {
    grant_in(tenant("acme"), "admin").await?;
    redhaven_tenant::enter(tenant("globex"), async {
        registrar::<TenantRole>()
            .await?
            .create_permission("ship orders", "web")
            .await
    })
    .await?;

    let mut seen = Vec::new();
    for id in ["acme", "globex"] {
        let names = redhaven_tenant::enter(tenant(id), async {
            registrar::<TenantRole>()
                .await?
                .cached_permission_names("web")
                .await
        })
        .await?;
        seen.push(names);
    }

    assert_eq!(seen, [["edit articles"], ["edit articles"]]);
    Ok(())
}
