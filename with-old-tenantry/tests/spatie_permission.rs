//! `redhaven-tenant-spatie-permission` in an application with Tenantry 0.12.0, from crates.io.
//! That Tenantry says nothing through `redhaven-tenant-contract`, so the adapter sees no tenancy package.
//! Its provider sets the config section `redhaven_tenantry::Tenancy`, and the adapter tells it by
//! that.

use std::sync::{Arc, Mutex};

use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, values};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_permission::{Error, TenantRegistrar, TenantRole};
use redhaven_tenantry::{TenantId, TenantryServiceProvider};
use spatie_permission::Subject;

laravel::db::migrations!(fn migrations = "tests/migrations");

/// An account that roles are given to, by its key alone.
#[model(table = "accounts", morph = "account")]
#[derive(Authenticatable)]
struct Account {
    id: i64,
    email: String,
    #[serde(skip)]
    password: PasswordHash,
    #[serde(skip)]
    remember_token: Option<RememberToken>,
}

/// An application with one database, which has Spatie's tables. `TENANT_ADAPTERS_TEST_DATABASE`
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
            providers.add(spatie_permission::service_provider::<Account, TenantRole>());
        })
        .create()
}

fn without_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, TenantRole>());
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

async fn registrar() -> laravel::Result<laravel::container::Inject<TenantRegistrar>> {
    laravel::resolve::<TenantRegistrar>().await
}

fn account() -> Subject {
    Subject::new("account", 1, "web")
}

/// The role names of the account `1`.
async fn names() -> laravel::Result<Vec<String>> {
    registrar().await?.user(account())?.get_role_names().await
}

async fn create_role() -> laravel::Result<()> {
    registrar()
        .await?
        .create_role("admin", "web", None)
        .await
        .map(drop)
}

async fn create_permission() -> laravel::Result<()> {
    registrar()
        .await?
        .create_permission("edit articles", "web")
        .await
        .map(drop)
}

#[test]
fn the_program_has_no_tenancy_package_that_the_adapter_reads() {
    assert!(redhaven_tenant_contract::tenancy().is_none());
}

#[laravel::test(app = with_the_provider)]
async fn with_the_provider_of_tenantry_0_12_0_each_create_stops_before_any_sql() {
    let attempts = attempts();

    let done = [
        create_role().await,
        create_permission().await,
        redhaven_tenantry::run(tenant("acme"), create_role).await,
        redhaven_tenantry::run(tenant("acme"), create_permission).await,
    ];

    for done in done {
        let error = done.expect_err("the adapter stops the create");
        assert!(
            matches!(
                error.downcast_ref::<Error>(),
                Some(Error::OldTenantry {
                    tenantry: "redhaven-tenantry",
                })
            ),
            "{error}"
        );
        assert!(
            error
                .to_string()
                .contains("run `cargo update -p redhaven-tenantry`"),
            "{error}"
        );
    }
    assert_eq!(*attempts.lock().unwrap(), Vec::<String>::new());
}

#[laravel::test(app = with_the_provider)]
async fn with_the_provider_of_tenantry_0_12_0_a_read_finds_no_role() -> laravel::Result<()> {
    db::table("roles")
        .insert(values! { tenant_id: "", name: "admin", guard_name: "web" })
        .await?;
    let key: i64 = db::table("roles").value("id").await?.expect("the role");
    db::table("model_has_roles")
        .insert(values! { role_id: key, model_type: "account", model_id: 1 })
        .await?;

    assert_eq!(names().await?, Vec::<String>::new());
    assert_eq!(
        redhaven_tenantry::run(tenant("acme"), names).await?,
        Vec::<String>::new()
    );
    Ok(())
}

#[laravel::test(app = without_the_provider)]
async fn without_its_provider_tenantry_0_12_0_runs_work_in_tenants_that_share_each_role()
-> laravel::Result<()> {
    redhaven_tenantry::run(tenant("acme"), async || {
        create_role().await?;
        registrar()
            .await?
            .user(account())?
            .assign_role("admin")
            .await
    })
    .await?;

    let in_globex = redhaven_tenantry::run(tenant("globex"), names).await?;

    assert_eq!(in_globex, ["admin"]);
    let rows: Vec<(String, String)> = db::table("roles")
        .select(["tenant_id", "name"])
        .get()
        .await?;
    assert_eq!(rows, [(String::new(), "admin".to_owned())]);
    Ok(())
}
