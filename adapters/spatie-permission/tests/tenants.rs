//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant_contract::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use redhaven_tenant_contract::{Current, Tenancy};
use redhaven_tenant_spatie_permission::{
    Error, HasTenantRoles, TenantPermission, TenantRole, TenantTeamRole, delete_model_assignments,
};
use spatie_permission::{GrantModel, PermissionAttached, PermissionModel, RoleModel};

redhaven_tenant_contract::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Gives the account `1` the role `name`, which has the permission `edit articles`, with the work
/// in `scope`.
async fn grant_in(scope: Current, name: &str) -> laravel::Result<()> {
    redhaven_tenant_contract::enter(scope, async {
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
    redhaven_tenant_contract::enter(scope, async {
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
    for table in redhaven_tenant_contract::tenant_tables() {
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
    let mut tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();
    tables.sort_unstable();

    assert_eq!(
        tables,
        [("permissions", "tenant_id"), ("roles", "tenant_id")]
    );
    assert_eq!(
        redhaven_tenant_contract::tenancy().map(Tenancy::name),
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
    let found = redhaven_tenant_contract::enter(tenant("globex"), async {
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
    let (role, permission) = redhaven_tenant_contract::enter(tenant("acme"), async {
        let registrar = registrar::<TenantRole>().await?;
        let role = registrar.create_role("admin", "web", None).await?;
        let permission = registrar.create_permission("edit articles", "web").await?;
        Ok::<_, laravel::Error>((role, permission))
    })
    .await?;

    let refused = redhaven_tenant_contract::enter(tenant("globex"), async {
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
    let deleted = redhaven_tenant_contract::enter(tenant("globex"), async {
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
    let role = redhaven_tenant_contract::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .create_role("admin", "web", None)
            .await
    })
    .await?;
    let (in_acme, in_globex, in_central) = (
        redhaven_tenant_contract::enter(tenant("acme"), async { role.grant_key() }).await,
        redhaven_tenant_contract::enter(tenant("globex"), async { role.grant_key() }).await,
        redhaven_tenant_contract::enter(Current::Central, async { role.grant_key() }).await,
    );
    let outside =
        redhaven_tenant_contract::enter(Current::Outside, async { role.grant_key() }).await;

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
    let (role, permission, names, can) =
        redhaven_tenant_contract::enter(Current::Outside, work).await?;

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
        let created = redhaven_tenant_contract::enter(tenant(&id), async {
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
    redhaven_tenant_contract::enter(tenant("acme"), async {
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
        redhaven_tenant_contract::enter(tenant(id), async {
            let registrar = registrar::<TenantTeamRole>().await?;
            registrar.create_role("editor", "web", Some("1")).await?;
            registrar.create_role("member", "web", None).await?;
            let user = registrar.user(account(1).for_team(1))?;
            user.assign_roles(["editor", "member"]).await
        })
        .await?;
    }
    delete_tenant("globex").await?;

    let seen = redhaven_tenant_contract::enter(tenant("acme"), async {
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
    let in_globex = redhaven_tenant_contract::enter(tenant("globex"), async {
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
    redhaven_tenant_contract::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .create_role("admin", "web", None)
            .await
    })
    .await?;

    let found = redhaven_tenant_contract::enter(tenant("Acme"), async {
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
    redhaven_tenant_contract::enter(tenant("acme"), async {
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
/// catalog that one tenant reads first is the one the others read. The README's Limits say so, and
/// name `TenantPermission::names`, which reads each tenant's own.
#[laravel::test(app = common::create)]
async fn spatie_s_catalog_of_permission_names_is_one_for_every_tenant() -> laravel::Result<()> {
    grant_in(tenant("acme"), "admin").await?;
    redhaven_tenant_contract::enter(tenant("globex"), async {
        registrar::<TenantRole>()
            .await?
            .create_permission("ship orders", "web")
            .await
    })
    .await?;

    let mut seen = Vec::new();
    for id in ["acme", "globex"] {
        let names = redhaven_tenant_contract::enter(tenant(id), async {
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

#[laravel::test(app = common::create)]
async fn each_tenant_reads_the_names_of_its_own_permissions() -> laravel::Result<()> {
    grant_in(tenant("acme"), "admin").await?;
    for (scope, name, guard) in [
        (tenant("acme"), "use the api", "api"),
        (tenant("globex"), "ship orders", "web"),
        (Current::Central, "manage tenants", "web"),
    ] {
        redhaven_tenant_contract::enter(scope, async {
            registrar::<TenantRole>()
                .await?
                .create_permission(name, guard)
                .await
        })
        .await?;
    }
    grant_in(tenant("acme"), "editor").await?;
    redhaven_tenant_contract::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .create_permission("delete articles", "web")
            .await
    })
    .await?;

    let names = async |scope, guard| {
        redhaven_tenant_contract::enter(scope, TenantPermission::names(guard)).await
    };
    assert_eq!(
        names(tenant("acme"), "web").await?,
        ["delete articles", "edit articles"]
    );
    assert_eq!(names(tenant("acme"), "api").await?, ["use the api"]);
    assert_eq!(names(tenant("globex"), "web").await?, ["ship orders"]);
    assert_eq!(names(Current::Central, "web").await?, ["manage tenants"]);
    assert_eq!(names(tenant("initech"), "web").await?, Vec::<String>::new());
    let outside = names(Current::Outside, "web").await.unwrap_err();
    assert!(matches!(adapter(&outside), Error::Outside), "{outside}");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_account_s_helpers_read_and_write_the_roles_of_the_work_s_tenant() -> laravel::Result<()>
{
    let account = new_account("ada@example.com").await?;
    redhaven_tenant_contract::enter(tenant("acme"), async {
        let registrar = registrar::<TenantRole>().await?;
        for name in ["edit articles", "publish articles", "delete articles"] {
            registrar.create_permission(name, "web").await?;
        }
        let editor = registrar.create_role("editor", "web", None).await?;
        registrar.create_role("writer", "web", None).await?;
        editor.give_permission_to("edit articles").await?;

        account.assign_role("editor").await?;
        account.give_permission_to("publish articles").await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    redhaven_tenant_contract::enter(tenant("globex"), async {
        let registrar = registrar::<TenantRole>().await?;
        registrar.create_permission("edit articles", "web").await?;
        registrar.create_role("editor", "web", None).await
    })
    .await?;

    let in_acme = redhaven_tenant_contract::enter(tenant("acme"), async {
        let all: Vec<String> = account
            .get_all_permissions()
            .await?
            .into_iter()
            .map(|permission| permission.name)
            .collect();
        Ok::<_, laravel::Error>((
            account.has_role("editor").await?,
            account.has_any_role(["writer", "editor"]).await?,
            account.has_all_roles(["writer", "editor"]).await?,
            account.get_role_names().await?,
            account.has_permission_to("edit articles").await?,
            account.check_permission_to("delete articles").await?,
            account
                .has_any_permission(["delete articles", "publish articles"])
                .await?,
            account
                .has_all_permissions(["edit articles", "publish articles"])
                .await?,
            account.has_direct_permission("edit articles").await?,
            account.get_permission_names().await?,
            all,
        ))
    })
    .await?;
    assert_eq!(
        in_acme,
        (
            true,
            true,
            false,
            vec!["editor".to_owned()],
            true,
            false,
            true,
            true,
            false,
            vec!["publish articles".to_owned()],
            vec!["edit articles".to_owned(), "publish articles".to_owned()],
        )
    );

    let in_globex = redhaven_tenant_contract::enter(tenant("globex"), async {
        Ok::<_, laravel::Error>((
            account.has_role("editor").await?,
            account.check_permission_to("edit articles").await?,
            account.get_role_names().await?,
            account.get_permission_names().await?,
        ))
    })
    .await?;
    assert_eq!(in_globex, (false, false, Vec::new(), Vec::new()));

    let changed = redhaven_tenant_contract::enter(tenant("acme"), async {
        account.sync_roles(["writer"]).await?;
        account
            .sync_permissions(["edit articles", "delete articles"])
            .await?;
        account.revoke_permission_to("edit articles").await?;
        let roles = account.get_role_names().await?;
        account.remove_role("writer").await?;
        Ok::<_, laravel::Error>((
            roles,
            account.get_role_names().await?,
            account.get_permission_names().await?,
        ))
    })
    .await?;
    assert_eq!(
        changed,
        (
            vec!["writer".to_owned()],
            Vec::new(),
            vec!["delete articles".to_owned()]
        )
    );
    Ok(())
}

/// The names of the permissions of the role `name` in the tenant `id`.
async fn permissions_of<R: RoleModel>(id: &str, name: &str) -> laravel::Result<Vec<String>> {
    redhaven_tenant_contract::enter(tenant(id), async {
        let registrar = registrar::<R>().await?;
        let role = registrar.find_role(name, "web", None).await?;
        let mut names: Vec<String> = registrar
            .role(&role)
            .await?
            .permissions()
            .await?
            .into_iter()
            .map(|permission| permission.grant_name().to_owned())
            .collect();
        names.sort();
        Ok(names)
    })
    .await
}

/// Creates the permissions `edit`, `publish`, and `delete`, and the role `editor`, in the tenants
/// `acme` and `globex`.
async fn three_permissions_and_an_editor<R: RoleModel>() -> laravel::Result<()> {
    for id in ["acme", "globex"] {
        redhaven_tenant_contract::enter(tenant(id), async {
            let registrar = registrar::<R>().await?;
            for name in ["edit", "publish", "delete"] {
                registrar.create_permission(name, "web").await?;
            }
            registrar.create_role("editor", "web", None).await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_helpers_of_a_role_change_its_permissions_in_its_tenant() -> laravel::Result<()> {
    three_permissions_and_an_editor::<TenantRole>().await?;
    let editor = async || {
        let registrar = registrar::<TenantRole>().await?;
        registrar.find_role("editor", "web", None).await
    };

    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor().await?.give_permission_to("edit").await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantRole>("acme", "editor").await?,
        ["edit"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor()
            .await?
            .give_permissions_to(["publish", "delete"])
            .await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantRole>("acme", "editor").await?,
        ["delete", "edit", "publish"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor().await?.revoke_permission_to("publish").await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantRole>("acme", "editor").await?,
        ["delete", "edit"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        let publish = TenantPermission::names("web").await?;
        assert_eq!(publish, ["delete", "edit", "publish"]);
        let permissions = registrar::<TenantRole>()
            .await?
            .find_permission("publish", "web")
            .await?;
        editor().await?.sync_permissions(&[permissions]).await
    })
    .await?;

    assert_eq!(
        permissions_of::<TenantRole>("acme", "editor").await?,
        ["publish"]
    );
    assert_eq!(
        permissions_of::<TenantRole>("globex", "editor").await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[laravel::test(app = common::create_with_teams)]
async fn the_helpers_of_a_team_s_role_change_its_permissions_in_its_tenant() -> laravel::Result<()>
{
    three_permissions_and_an_editor::<TenantTeamRole>().await?;
    let editor = async || {
        let registrar = registrar::<TenantTeamRole>().await?;
        registrar.find_role("editor", "web", None).await
    };

    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor().await?.give_permission_to("edit").await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantTeamRole>("acme", "editor").await?,
        ["edit"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor()
            .await?
            .give_permissions_to(["publish", "delete"])
            .await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantTeamRole>("acme", "editor").await?,
        ["delete", "edit", "publish"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        editor().await?.revoke_permission_to("publish").await
    })
    .await?;
    assert_eq!(
        permissions_of::<TenantTeamRole>("acme", "editor").await?,
        ["delete", "edit"]
    );
    redhaven_tenant_contract::enter(tenant("acme"), async {
        let permissions = registrar::<TenantTeamRole>()
            .await?
            .find_permission("publish", "web")
            .await?;
        editor().await?.sync_permissions(&[permissions]).await
    })
    .await?;

    assert_eq!(
        permissions_of::<TenantTeamRole>("acme", "editor").await?,
        ["publish"]
    );
    assert_eq!(
        permissions_of::<TenantTeamRole>("globex", "editor").await?,
        Vec::<String>::new()
    );
    Ok(())
}

/// Gives the account `1` the role `admin` and the direct permission `edit articles` in each
/// tenant, and in central.
async fn the_account_in_each_tenant() -> laravel::Result<()> {
    for scope in [tenant("acme"), tenant("globex"), Current::Central] {
        grant_in(scope.clone(), "admin").await?;
        redhaven_tenant_contract::enter(scope, async {
            registrar::<TenantRole>()
                .await?
                .user(account(1))?
                .give_permission_to("edit articles")
                .await
        })
        .await?;
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_model_s_assignments_keeps_those_of_the_other_tenants() -> laravel::Result<()> {
    the_account_in_each_tenant().await?;

    redhaven_tenant_contract::enter(tenant("acme"), delete_model_assignments("account", "1"))
        .await?;

    assert_eq!(seen_in(tenant("acme")).await?, none());
    let admin = (vec!["admin".to_owned()], true);
    assert_eq!(seen_in(tenant("globex")).await?, admin);
    assert_eq!(seen_in(Current::Central).await?, admin);
    assert_eq!(count("model_has_roles").await?, 2);
    assert_eq!(count("model_has_permissions").await?, 2);

    redhaven_tenant_contract::enter(Current::Central, delete_model_assignments("account", "1"))
        .await?;
    assert_eq!(seen_in(tenant("globex")).await?, admin);
    assert_eq!(count("model_has_roles").await?, 1);
    assert_eq!(count("model_has_permissions").await?, 1);

    redhaven_tenant_contract::enter(tenant("globex"), delete_model_assignments("account", "2"))
        .await?;
    assert_eq!(count("model_has_roles").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn outside_every_scope_the_delete_of_a_model_s_assignments_is_refused() -> laravel::Result<()>
{
    the_account_in_each_tenant().await?;

    let outside =
        redhaven_tenant_contract::enter(Current::Outside, delete_model_assignments("account", "1"))
            .await
            .unwrap_err();
    let not_a_key =
        redhaven_tenant_contract::enter(tenant("acme"), delete_model_assignments("account", "ada"))
            .await
            .unwrap_err();

    assert!(matches!(adapter(&outside), Error::Outside), "{outside}");
    assert!(not_a_key.downcast_ref::<Error>().is_none(), "{not_a_key}");
    assert_eq!(count("model_has_roles").await?, 3);
    assert_eq!(count("model_has_permissions").await?, 3);
    Ok(())
}

/// Spatie's own `delete_model_assignments` deletes the model's rows in each tenant of the
/// database. The README's Limits say so, and name the crate's `delete_model_assignments`.
#[laravel::test(app = common::create)]
async fn spatie_s_delete_of_a_model_s_assignments_deletes_them_in_each_tenant()
-> laravel::Result<()> {
    the_account_in_each_tenant().await?;

    redhaven_tenant_contract::enter(tenant("acme"), async {
        registrar::<TenantRole>()
            .await?
            .delete_model_assignments("account", "1")
            .await
    })
    .await?;

    assert_eq!(seen_in(tenant("globex")).await?, none());
    assert_eq!(count("model_has_roles").await?, 0);
    assert_eq!(count("model_has_permissions").await?, 0);
    Ok(())
}
