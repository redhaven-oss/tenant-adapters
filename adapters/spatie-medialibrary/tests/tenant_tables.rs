//! Each table that the crate creates holds tenant rows. So each is a tenant table that the crate
//! declares with `tenant_table!`, with its column, and an index that starts with the tenant. A
//! tenancy package deletes the rows of the tenant tables alone.
//!
//! The crate copies Spatie's tables, because Spatie's migrations aren't functions. So the test also
//! checks that `create_tables` makes the tables that Spatie's migrations and `add_tenant_columns`
//! make.
//!
//! The tables are the same on each database, so the test reads them on SQLite, whose catalog is
//! the simplest to read.

mod common;

use common::{disk, library, memory, migrations};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

/// The tables of the framework: no adapter creates them.
const NOT_THE_ADAPTER_S: [&str; 1] = ["migrations"];

fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", memory());
            config.filesystems.add_disk(
                "public",
                laravel::config::filesystems::LocalDisk::new(disk()).public(),
            );
        })
        .with_services(|services| {
            services.instance(library());
        })
}

/// The crate's migration, `create_tables`.
fn with_the_crate_s_tables() -> Application {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider().without_migrations());
        })
        .refresh_database()
        .create()
}

/// Spatie's migrations, then `add_tenant_columns`.
fn with_spatie_s_tables() -> Application {
    base()
        .with_migrations(spatie_migrations())
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider());
        })
        .refresh_database()
        .create()
}

/// Each table of the database that the adapter created, with how its rows go when a tenant goes.
async fn tables() -> laravel::Result<Vec<(String, String)>> {
    let mut tables = Vec::new();
    for name in names().await? {
        tables.push((name.clone(), going(&name).await?));
    }
    Ok(tables)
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

/// How the rows of `table` go: `tenant table` when the crate declares it, it has its column, and
/// an index starts with it. Else what it lacks.
async fn going(table: &str) -> laravel::Result<String> {
    let Some(declared) =
        redhaven_tenant_contract::tenant_tables().find(|declared| declared.table() == table)
    else {
        return Ok("stays".to_owned());
    };
    let (columns, indexes) = schema(table).await?;
    if !columns
        .iter()
        .any(|column| column.starts_with(&format!("{} ", declared.column())))
    {
        return Ok(format!(
            "declared, without the column {}",
            declared.column()
        ));
    }
    if !indexes.iter().any(|index| {
        index.starts_with(&format!("{} ", declared.column())) || index == declared.column()
    }) {
        return Ok(format!(
            "declared, without an index on {}",
            declared.column()
        ));
    }
    Ok("tenant table".to_owned())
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
    [
        ("media", "tenant table"),
        ("temporary_uploads", "tenant table"),
    ]
    .map(|(table, going)| (table.to_owned(), going.to_owned()))
    .to_vec()
}

#[laravel::test(app = with_the_crate_s_tables)]
async fn each_row_of_the_crate_s_tables_goes_with_its_tenant() -> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}

#[laravel::test(app = with_spatie_s_tables)]
async fn each_row_of_spatie_s_tables_with_the_tenant_columns_goes_with_its_tenant()
-> laravel::Result<()> {
    assert_eq!(tables().await?, expected());
    Ok(())
}

/// The schema of `create_tables`, as text. Spatie's migrations and `add_tenant_columns` make the
/// same.
fn the_crate_s_schema() -> Vec<(String, Vec<String>, Vec<String>)> {
    let strings = |items: &[&str]| {
        items
            .iter()
            .map(|&item| item.to_owned())
            .collect::<Vec<_>>()
    };
    vec![
        (
            "media".to_owned(),
            strings(&[
                "collection_name varchar required=1 default=None key=0",
                "data TEXT required=1 default=None key=0",
                "id INTEGER required=1 default=None key=1",
                "owner_id varchar required=1 default=None key=0",
                "owner_kind varchar required=1 default=None key=0",
                "revision INTEGER required=1 default=None key=0",
                "tenant_id varchar required=1 default=Some(\"''\") key=0",
            ]),
            strings(&[
                "owner_kind owner_id collection_name unique=0",
                "tenant_id owner_kind owner_id unique=0",
            ]),
        ),
        (
            "temporary_uploads".to_owned(),
            strings(&[
                "id INTEGER required=1 default=None key=1",
                "media_id INTEGER required=0 default=None key=0",
                "session_id varchar required=1 default=None key=0",
                "tenant_id varchar required=1 default=Some(\"''\") key=0",
                "uploaded_at INTEGER required=1 default=None key=0",
                "uuid varchar required=0 default=None key=0",
            ]),
            strings(&[
                "tenant_id uploaded_at unique=0",
                "uploaded_at unique=0",
                "uuid unique=1",
            ]),
        ),
    ]
}

#[laravel::test(app = with_the_crate_s_tables)]
async fn create_tables_makes_spatie_s_tables_with_the_tenant_columns() -> laravel::Result<()> {
    assert_eq!(schemas().await?, the_crate_s_schema());
    Ok(())
}

#[laravel::test(app = with_spatie_s_tables)]
async fn spatie_s_migrations_and_add_tenant_columns_make_the_tables_of_create_tables()
-> laravel::Result<()> {
    assert_eq!(schemas().await?, the_crate_s_schema());
    Ok(())
}
