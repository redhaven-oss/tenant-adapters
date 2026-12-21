//! `redhaven-tenant-spatie-tags` in an application with Tenantry 0.12.0, from crates.io. That
//! Tenantry says nothing through `redhaven-tenant-contract`, so the adapter sees no tenancy package. Its
//! provider sets the config section `redhaven_tenantry::Tenancy`, and the adapter tells it by that.

use std::sync::{Arc, Mutex};

use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_tags::{Error, TenantTag, TenantTaggable, TenantTags};
use redhaven_tenantry::{TenantId, TenantryServiceProvider};
use spatie_tags::Tags;

laravel::db::migrations!(fn migrations = "tests/migrations");

/// An application with one database, which has the adapter's tables. `TENANT_ADAPTERS_TEST_DATABASE`
/// holds the URL of a PostgreSQL, MySQL, or MariaDB database. Without it, the connection gets a
/// new, empty SQLite database in memory.
fn configure() -> ApplicationBuilder {
    let database = if let Ok(url) = std::env::var("TENANT_ADAPTERS_TEST_DATABASE") {
        ConnectionConfig::new(url)
    } else {
        let mut memory = ConnectionConfig::new("sqlite::memory:");
        memory.max_connections = 1;
        memory
    };
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database.clone());
        })
        .refresh_database()
}

fn with_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(TenantryServiceProvider::new());
            providers.add(spatie_tags::service_provider());
        })
        .create()
}

fn without_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(spatie_tags::service_provider());
        })
        .create()
}

/// The SQL of each statement that tries to reach the database from now on.
fn attempts() -> Arc<Mutex<Vec<String>>> {
    let attempts = Arc::new(Mutex::new(Vec::new()));
    db::manager().before_executing({
        let attempts = Arc::clone(&attempts);
        move |query| {
            attempts.lock().unwrap().push(query.sql.clone());
            Ok(())
        }
    });
    attempts
}

fn tenant(id: &str) -> TenantId {
    id.parse().unwrap()
}

fn tags() -> TenantTags {
    Tags::for_model::<TenantTag>("en").expect("`en` is a locale")
}

async fn create() -> laravel::Result<()> {
    tags().find_or_create("rust", None).await?;
    Ok(())
}

async fn attach() -> laravel::Result<()> {
    TenantTaggable::new("note", 1)
        .attach_names(&tags(), &["rust"], None)
        .await?;
    Ok(())
}

async fn names() -> laravel::Result<usize> {
    Ok(Tags::<TenantTag>::ordered().get().await?.len())
}

/// Whether `error` holds the crate's error that names Tenantry, and its fix.
fn is_old_tenantry(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<Error>(),
        Some(Error::OldTenantry {
            tenantry: "redhaven-tenantry"
        })
    ) && error
        .to_string()
        .contains("run `cargo update -p redhaven-tenantry`")
}

#[test]
fn the_program_has_no_tenancy_package_that_the_adapter_reads() {
    assert!(redhaven_tenant_contract::tenancy().is_none());
}

#[laravel::test(app = with_the_provider)]
async fn with_the_provider_of_tenantry_0_12_0_each_write_stops_before_its_sql_and_reads_find_none()
-> laravel::Result<()> {
    let attempts = attempts();

    let done = [
        create().await,
        attach().await,
        TenantTag::types().await.map(drop),
        TenantTag::set_order(&[]).await,
        TenantTaggable::new("note", 1).detach_all().await.map(drop),
        redhaven_tenantry::run(tenant("acme"), create).await,
    ];

    for done in done {
        let error = done.expect_err("the adapter stops the work");
        assert!(is_old_tenantry(&error), "{error}");
    }
    assert_eq!(names().await?, 0);
    assert_eq!(redhaven_tenantry::run(tenant("acme"), names).await?, 0);
    let written: Vec<_> = attempts
        .lock()
        .unwrap()
        .iter()
        .filter(|sql| sql.contains("tag") && !sql.trim_start().to_lowercase().starts_with("select"))
        .cloned()
        .collect();
    assert_eq!(written, Vec::<String>::new());
    Ok(())
}

#[laravel::test(app = without_the_provider)]
async fn without_its_provider_tenantry_0_12_0_runs_work_in_tenants_that_share_each_tag()
-> laravel::Result<()> {
    redhaven_tenantry::run(tenant("acme"), create).await?;

    let in_globex = redhaven_tenantry::run(tenant("globex"), names).await?;

    assert_eq!(in_globex, 1);
    let rows: Vec<(String,)> = db::table("tags").select(["tenant_id"]).get().await?;
    assert_eq!(rows, [(String::new(),)]);
    Ok(())
}
