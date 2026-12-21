//! Each table that the crate creates holds tenant rows. So each is a tenant table that the crate
//! declares with `tenant_table!`, or each of its rows goes with a row of such a table, by a foreign
//! key that cascades on delete. A tenancy package deletes the rows of the tenant tables alone.
//!
//! The tables are the same on each database, so the test reads them on SQLite, whose catalog is
//! the simplest to read.

mod common;

use common::{Account, memory, migrations, team_migrations};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_permission::{TenantRole, TenantTeamRole};

/// The tables of the application, the test's own and the framework's: no adapter creates them.
const NOT_THE_ADAPTER_S: [&str; 2] = ["accounts", "migrations"];

fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", memory());
        })
}

fn without_teams() -> Application {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, TenantRole>());
        })
        .refresh_database()
        .create()
}

fn with_teams() -> Application {
    base()
        .with_env("PERMISSION_TEAMS", "true")
        .with_migrations(team_migrations())
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, TenantTeamRole>());
        })
        .refresh_database()
        .create()
}

/// Each table of the database that the adapter created, with how its rows go when a tenant goes.
async fn tables() -> laravel::Result<Vec<(String, String)>> {
    let names: Vec<(String,)> = db::default_connection()?
        .query("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .select_as::<(String,)>()
        .await?;
    let mut tables = Vec::new();
    for (name,) in names {
        if NOT_THE_ADAPTER_S.contains(&name.as_str()) {
            continue;
        }
        tables.push((name.clone(), going(&name).await?));
    }
    tables.sort_unstable();
    Ok(tables)
}

/// How the rows of `table` go: `tenant table` when the crate declares it and it has its column,
/// `with <table>` for each tenant table whose deletes cascade to it, or `stays`.
async fn going(table: &str) -> laravel::Result<String> {
    let declared =
        redhaven_tenant_contract::tenant_tables().find(|declared| declared.table() == table);
    if let Some(declared) = declared {
        let columns: Vec<(String,)> = db::default_connection()?
            .query(db::AssertSqlSafe(format!(
                "SELECT name FROM pragma_table_info('{table}')"
            )))
            .select_as::<(String,)>()
            .await?;
        if columns.iter().any(|(column,)| column == declared.column()) {
            return Ok("tenant table".to_owned());
        }
        return Ok(format!(
            "declared, without the column {}",
            declared.column()
        ));
    }
    let keys: Vec<(String, String, String)> = db::default_connection()?
        .query(db::AssertSqlSafe(format!(
            "SELECT \"table\", \"from\", on_delete FROM pragma_foreign_key_list('{table}')"
        )))
        .select_as()
        .await?;
    let notnull: Vec<(String, i64)> = db::default_connection()?
        .query(db::AssertSqlSafe(format!(
            "SELECT name, \"notnull\" FROM pragma_table_info('{table}')"
        )))
        .select_as()
        .await?;
    let mut with: Vec<String> = keys
        .into_iter()
        .filter(|(parent, column, on_delete)| {
            let required = notnull
                .iter()
                .any(|(name, set)| name == column && *set == 1);
            let declared = redhaven_tenant_contract::tenant_tables()
                .any(|declared| declared.table() == parent);
            declared && required && on_delete == "CASCADE"
        })
        .map(|(parent, _, _)| format!("with {parent}"))
        .collect();
    with.sort_unstable();
    with.dedup();
    if with.is_empty() {
        return Ok("stays".to_owned());
    }
    Ok(with.join(", "))
}

fn expected() -> Vec<(String, String)> {
    [
        ("model_has_permissions", "with permissions"),
        ("model_has_roles", "with roles"),
        ("permissions", "tenant table"),
        ("role_has_permissions", "with permissions, with roles"),
        ("roles", "tenant table"),
    ]
    .map(|(table, going)| (table.to_owned(), going.to_owned()))
    .to_vec()
}

#[laravel::test(app = without_teams)]
async fn each_row_of_the_tables_without_teams_goes_with_its_tenant() -> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}

#[laravel::test(app = with_teams)]
async fn each_row_of_the_tables_with_teams_goes_with_its_tenant() -> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}
