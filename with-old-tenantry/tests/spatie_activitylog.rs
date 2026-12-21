//! `redhaven-tenant-spatie-activitylog` in an application with Tenantry 0.12.0, from crates.io.
//! That Tenantry says nothing through `redhaven-tenant-contract`, so the adapter sees no tenancy package.
//! Its provider sets the config section `redhaven_tenantry::Tenancy`, and the adapter tells it by
//! that.

use std::sync::{Arc, Mutex};

use laravel::config::database::ConnectionConfig;
use laravel::container::Inject;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_activitylog::{Error, TenantActivity, TenantActivityQuery};
use redhaven_tenantry::{TenantId, TenantryServiceProvider};
use spatie_activitylog::ModelActivityLog;

laravel::db::migrations!(fn migrations = "tests/migrations");

/// An application with one database, which has Spatie's table. `TENANT_ADAPTERS_TEST_DATABASE`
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
            providers.add(
                spatie_activitylog::service_provider_with_model::<TenantActivity>()
                    .without_migrations(),
            );
        })
        .create()
}

fn without_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(
                spatie_activitylog::service_provider_with_model::<TenantActivity>()
                    .without_migrations(),
            );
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

async fn logger() -> laravel::Result<Inject<ModelActivityLog<TenantActivity>>> {
    laravel::resolve::<ModelActivityLog<TenantActivity>>().await
}

async fn log() -> laravel::Result<()> {
    logger().await?.activity().log("published").await?;
    Ok(())
}

async fn descriptions() -> laravel::Result<Vec<String>> {
    let activities = TenantActivityQuery::default()
        .get(&*logger().await?)
        .await?;
    Ok(activities
        .into_iter()
        .map(|activity| activity.description)
        .collect())
}

async fn clean() -> laravel::Result<()> {
    logger().await?.clean(1, None).await?;
    Ok(())
}

/// Whether `error` holds the crate's error that names Tenantry, and its fix. Spatie's
/// `Error::Framework` holds the framework's error, which holds the crate's.
fn is_old_tenantry(error: &laravel::Error) -> bool {
    let held = error.downcast_ref::<Error>().or_else(|| {
        match error.downcast_ref::<spatie_activitylog::Error>()? {
            spatie_activitylog::Error::Framework(inner) => inner.downcast_ref::<Error>(),
            _ => None,
        }
    });
    matches!(
        held,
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
async fn with_the_provider_of_tenantry_0_12_0_each_log_read_and_clean_stops_before_any_sql() {
    let attempts = attempts();

    let done = [
        log().await,
        descriptions().await.map(drop),
        clean().await,
        redhaven_tenantry::run(tenant("acme"), log).await,
        redhaven_tenantry::run(tenant("acme"), || async { descriptions().await.map(drop) }).await,
    ];

    for done in done {
        let error = done.expect_err("the adapter stops the work");
        assert!(is_old_tenantry(&error), "{error}");
    }
    let written: Vec<_> = attempts
        .lock()
        .unwrap()
        .iter()
        .filter(|sql| sql.contains("activity_log"))
        .cloned()
        .collect();
    assert_eq!(written, Vec::<String>::new());
}

#[laravel::test(app = without_the_provider)]
async fn without_its_provider_tenantry_0_12_0_runs_work_in_tenants_that_share_each_activity()
-> laravel::Result<()> {
    redhaven_tenantry::run(tenant("acme"), log).await?;

    let in_globex = redhaven_tenantry::run(tenant("globex"), descriptions).await?;

    assert_eq!(in_globex, ["published"]);
    let rows: Vec<(String,)> = db::table("activity_log")
        .select(["tenant_id"])
        .get()
        .await?;
    assert_eq!(rows, [(String::new(),)]);
    Ok(())
}
