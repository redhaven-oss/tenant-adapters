//! Each table that the crate creates holds tenant rows. So each is a tenant table that the crate
//! declares with `tenant_table!`, with its column and an index that starts with it, or each of its
//! rows goes with a row of such a table, by a foreign key that cascades on delete. A tenancy
//! package deletes the rows of the tenant tables alone.
//!
//! The test also checks that `create_tables` makes the tables that Spatie's migration and
//! `add_tenant_columns` make.
//!
//! The tables are the same on each database, so the test reads them on SQLite, whose catalog is
//! the simplest to read.

mod common;

use common::{listen, memory, migrations};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

/// The tables of the framework and of the tests: no adapter creates them.
const NOT_THE_ADAPTER_S: [&str; 2] = ["migrations", "posts"];

fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", memory());
        })
        .with_providers(|providers| {
            providers.add(spatie_tags::service_provider());
        })
        .with_events(|events, _| listen(events))
}

/// The crate's migration, `create_tables`.
fn with_the_crate_s_tables() -> Application {
    base()
        .with_migrations(migrations())
        .refresh_database()
        .create()
}

/// Spatie's migration, then `add_tenant_columns`.
fn with_spatie_s_tables() -> Application {
    base()
        .with_migrations(spatie_migrations())
        .refresh_database()
        .create()
}

async fn names() -> laravel::Result<Vec<String>> {
    let names: Vec<(String,)> = db::default_connection()?
        .query("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
        .select_as::<(String,)>()
        .await?;
    let mut names: Vec<String> = names
        .into_iter()
        .map(|(name,)| name)
        .filter(|name| !NOT_THE_ADAPTER_S.contains(&name.as_str()))
        .collect();
    names.sort_unstable();
    Ok(names)
}

/// Each table of the database that the adapter created, with how its rows go when a tenant goes.
async fn tables() -> laravel::Result<Vec<(String, String)>> {
    let mut tables = Vec::new();
    for name in names().await? {
        tables.push((name.clone(), going(&name).await?));
    }
    Ok(tables)
}

/// How the rows of `table` go: `tenant table` when the crate declares it, it has its column, and
/// an index starts with it. `with <table>` for each tenant table whose deletes cascade to it. Else
/// `stays`, or what the tenant table lacks.
async fn going(table: &str) -> laravel::Result<String> {
    let (columns, indexes) = schema(table).await?;
    if let Some(declared) =
        redhaven_tenant_contract::tenant_tables().find(|declared| declared.table() == table)
    {
        let column = declared.column();
        if !columns
            .iter()
            .any(|found| found.starts_with(&format!("{column} ")))
        {
            return Ok(format!("declared, without the column {column}"));
        }
        if !indexes
            .iter()
            .any(|index| index.starts_with(&format!("{column} ")))
        {
            return Ok(format!("declared, without an index on {column}"));
        }
        return Ok("tenant table".to_owned());
    }
    let keys: Vec<(String, String, String)> = db::default_connection()?
        .query(db::AssertSqlSafe(format!(
            "SELECT \"table\", \"from\", on_delete FROM pragma_foreign_key_list('{table}')"
        )))
        .select_as()
        .await?;
    let mut with: Vec<String> = keys
        .into_iter()
        .filter(|(parent, column, on_delete)| {
            let required = columns.iter().any(|found| {
                found.starts_with(&format!("{column} ")) && found.contains("required=1")
            });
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

/// The columns of `table`, each its name, its type, whether it is required, and its default; and
/// its indexes, each its columns and whether it is unique.
async fn schema(table: &str) -> laravel::Result<(Vec<String>, Vec<String>)> {
    let connection = db::default_connection()?;
    let columns: Vec<(String, String, i64, Option<String>, i64)> = connection
        .query(db::AssertSqlSafe(format!(
            "SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_info('{table}')"
        )))
        .select_as()
        .await?;
    let mut columns: Vec<String> = columns
        .into_iter()
        .map(|(name, kind, required, default, key)| {
            format!("{name} {kind} required={required} default={default:?} key={key}")
        })
        .collect();
    columns.sort_unstable();
    let list: Vec<(String, i64)> = connection
        .query(db::AssertSqlSafe(format!(
            "SELECT name, \"unique\" FROM pragma_index_list('{table}')"
        )))
        .select_as()
        .await?;
    let mut indexes = Vec::new();
    for (index, unique) in list {
        let of: Vec<(String,)> = connection
            .query(db::AssertSqlSafe(format!(
                "SELECT name FROM pragma_index_info('{index}') ORDER BY seqno"
            )))
            .select_as()
            .await?;
        let of: Vec<String> = of.into_iter().map(|(name,)| name).collect();
        indexes.push(format!("{} unique={unique}", of.join(" ")));
    }
    indexes.sort_unstable();
    Ok((columns, indexes))
}

/// The schema of each table that the adapter created.
async fn schemas() -> laravel::Result<Vec<(String, Vec<String>, Vec<String>)>> {
    let mut schemas = Vec::new();
    for name in names().await? {
        let (columns, indexes) = schema(&name).await?;
        schemas.push((name, columns, indexes));
    }
    Ok(schemas)
}

fn expected() -> Vec<(String, String)> {
    [("taggables", "with tags"), ("tags", "tenant table")]
        .map(|(table, going)| (table.to_owned(), going.to_owned()))
        .to_vec()
}

#[laravel::test(app = with_the_crate_s_tables)]
async fn each_row_of_the_crate_s_tables_goes_with_its_tenant() -> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}

#[laravel::test(app = with_spatie_s_tables)]
async fn each_row_of_spatie_s_tables_with_the_tenant_column_goes_with_its_tenant()
-> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}

#[laravel::test(app = with_spatie_s_tables)]
async fn spatie_s_migration_and_add_tenant_columns_make_the_tables_of_create_tables()
-> laravel::Result<()> {
    let spatie_s = schemas().await?;
    let the_crate_s = with_the_crate_s_tables()
        .scope(async || schemas().await)
        .await?;

    assert_eq!(spatie_s, the_crate_s);
    let tags = &the_crate_s
        .iter()
        .find(|(name, _, _)| name == "tags")
        .expect("tags")
        .2;
    assert!(
        tags.contains(&"tenant_id type unique=0".to_owned()),
        "{tags:?}"
    );
    assert!(
        tags.contains(&"tenant_id order_column unique=0".to_owned()),
        "{tags:?}"
    );
    Ok(())
}
