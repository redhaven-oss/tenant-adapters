//! A program without a tenancy package, as most applications are. No crate of this test binary
//! submits a `Tenancy`. The binary enters a tenant itself, as no tenancy package would.

mod common;

use common::*;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_permission::{TenantRegistrar, TenantRole};
use spatie_permission::{GrantModel, PermissionModel, Registrar, Role, RoleModel};

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

#[test]
fn the_program_has_no_tenancy_package_and_still_names_the_tenant_tables() {
    let mut tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();
    tables.sort_unstable();

    assert!(redhaven_tenant_contract::tenancy().is_none());
    assert_eq!(
        tables,
        [("permissions", "tenant_id"), ("roles", "tenant_id")]
    );
}

/// Gives the account `account` the role `admin`, which has the permission `edit articles`. Then
/// reads what the account may do.
async fn grant(account_id: i64) -> laravel::Result<(Vec<String>, bool)> {
    let registrar = registrar::<TenantRole>().await?;
    let permission = registrar
        .find_or_create_permission("edit articles", "web")
        .await?;
    let admin = registrar.find_or_create_role("admin", "web", None).await?;
    registrar
        .role(&admin)
        .await?
        .give_permission_to(permission.identifier())
        .await?;
    let user = registrar.user(account(account_id))?;
    user.assign_role("admin").await?;

    Ok((
        user.get_role_names().await?,
        user.can("edit articles").await?,
    ))
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_only_work_in_a_tenant_has_a_tenant() -> laravel::Result<()> {
    let mut seen = Vec::new();
    for (scope, id) in [
        (tenant("acme"), 1),
        (Current::Central, 2),
        (Current::Outside, 3),
    ] {
        seen.push(redhaven_tenant_contract::enter(scope, grant(id)).await?);
    }

    let admin = (vec!["admin".to_owned()], true);
    assert_eq!(seen, [admin.clone(), admin.clone(), admin]);
    assert_eq!(
        rows("roles").await?,
        [row("", "admin"), row("acme", "admin")]
    );
    assert_eq!(
        rows("permissions").await?,
        [row("", "edit articles"), row("acme", "edit articles")]
    );
    let in_central = redhaven_tenant_contract::enter(Current::Central, async {
        let registrar = registrar::<TenantRole>().await?;
        let mut names = Vec::new();
        for id in 1..=3 {
            names.push(registrar.user(account(id))?.get_role_names().await?);
        }
        Ok::<_, laravel::Error>(names)
    })
    .await?;
    assert_eq!(
        in_central,
        [vec![], vec!["admin".to_owned()], vec!["admin".to_owned()]]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_a_tenant_s_id_still_has_1_to_63_characters()
-> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let work = async {
            let registrar = registrar::<TenantRole>().await?;
            let created = registrar.create_role("admin", "web", None).await;
            let found = registrar.find_role("admin", "web", None).await;
            Ok::<_, laravel::Error>((created, found))
        };
        let (created, found) = redhaven_tenant_contract::enter(tenant(&id), work).await?;

        let error = created.expect_err("the ID is invalid");
        assert!(
            matches!(
                adapter(&error),
                redhaven_tenant_spatie_permission::Error::InvalidTenant { length: found }
                    if *found == length
            ),
            "{error}"
        );
        let error = found.expect_err("no role is found");
        assert!(does_not_exist(&error), "{error}");
    }
    assert_eq!(count("roles").await?, 0);
    Ok(())
}

/// The same work through a registrar of `R`: what each step returns, as text.
async fn script<R: RoleModel<Key = i64>>(registrar: &Registrar<R>) -> laravel::Result<Vec<String>> {
    let mut seen = Vec::new();
    let mut note = |what: String| seen.push(what);
    let edit = registrar.create_permission("edit articles", "web").await?;
    let publish = registrar
        .create_permission("publish articles", "web")
        .await?;
    note(format!(
        "{:?}",
        registrar
            .create_permission("edit articles", "web")
            .await
            .is_err()
    ));
    let writer = registrar.create_role("writer", "web", None).await?;
    let admin = registrar.create_role("admin", "web", None).await?;
    note(format!(
        "{:?}",
        registrar.create_role("admin", "web", None).await.is_err()
    ));
    let writers = registrar.role(&writer).await?;
    writers.give_permission_to(edit.identifier()).await?;
    registrar
        .role(&admin)
        .await?
        .give_permissions_to([edit.identifier(), publish.identifier()])
        .await?;
    let ana = registrar.user(account(1))?;
    let bo = registrar.user(account(2))?;
    ana.assign_role("writer").await?;
    bo.assign_roles(["writer", "admin"]).await?;
    bo.give_permission_to("publish articles").await?;
    for user in [&ana, &bo] {
        note(format!("{:?}", user.get_role_names().await?));
        let names = user.get_all_permissions().await?;
        let names: Vec<_> = names.iter().map(GrantModel::grant_name).collect();
        note(format!("{names:?}"));
        note(format!("{:?}", user.can("publish articles").await?));
        note(format!("{:?}", user.has_role("admin").await?));
        note(format!(
            "{:?}",
            user.has_direct_permission("publish articles").await?
        ));
        note(format!("{:?}", user.check_permission_to("missing").await?));
    }
    let models = writers.models("account", None).await?;
    note(format!(
        "{:?}",
        models.iter().map(|subject| &subject.id).collect::<Vec<_>>()
    ));
    bo.sync_roles(["writer"]).await?;
    note(format!("{:?}", bo.get_role_names().await?));
    registrar.delete_role(&writer).await?;
    note(format!("{:?}", ana.get_role_names().await?));
    note(format!("{:?}", ana.has_role("writer").await?));
    note(format!(
        "{:?}",
        registrar.find_role("writer", "web", None).await.is_err()
    ));
    note(format!(
        "{:?}",
        registrar.cached_permission_names("web").await?
    ));
    Ok(seen)
}

fn with_spatie_alone() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database());
        })
        .with_migrations(spatie_migrations())
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, Role>());
        })
        .refresh_database()
        .create()
}

#[laravel::test(app = with_spatie_alone)]
async fn spatie_alone_does_the_work_of_the_script() -> laravel::Result<()> {
    let seen = script(&*registrar::<Role>().await?).await?;

    assert_eq!(seen, expected());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_the_crate_does_the_work_of_spatie_alone() -> laravel::Result<()>
{
    let outside = script(&*registrar::<TenantRole>().await?).await?;
    let in_central = redhaven_tenant_contract::enter(Current::Central, async {
        let registrar = TenantRegistrar::new(spatie_permission::PermissionConfig {
            cache_key: "central".into(),
            ..Default::default()
        })?;
        db_reset().await?;
        script(&registrar).await
    })
    .await?;

    assert_eq!(outside, expected());
    assert_eq!(in_central, expected());
    Ok(())
}

async fn db_reset() -> laravel::Result<()> {
    for table in [
        "model_has_roles",
        "model_has_permissions",
        "role_has_permissions",
        "roles",
        "permissions",
    ] {
        laravel::db::table(table).delete().await?;
    }
    Ok(())
}

/// What the script sees with Spatie alone.
fn expected() -> Vec<String> {
    [
        "true",
        "true",
        r#"["writer"]"#,
        r#"["edit articles"]"#,
        "false",
        "false",
        "false",
        "false",
        r#"["writer", "admin"]"#,
        r#"["edit articles", "publish articles"]"#,
        "true",
        "true",
        "true",
        "false",
        r#"["1", "2"]"#,
        r#"["writer"]"#,
        "[]",
        "false",
        "true",
        r#"["edit articles", "publish articles"]"#,
    ]
    .map(str::to_owned)
    .to_vec()
}
