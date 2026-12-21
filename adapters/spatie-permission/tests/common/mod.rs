#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a part of this module"
)]

use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::db::{self, col};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::{Current, Id};
use redhaven_tenant_spatie_permission::{TenantRole, TenantTeamRole};
use spatie_permission::{Registrar, RoleModel, Subject};

pub mod deployment;

laravel::db::migrations!(pub fn migrations = "tests/migrations");
laravel::db::migrations!(pub fn team_migrations = "tests/team_migrations");

/// An account that roles and permissions are given to.
#[model(table = "accounts", morph = "account")]
#[derive(Authenticatable)]
pub struct Account {
    pub id: i64,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
}

/// An application with one database, which has Spatie's tables, without teams.
pub fn create() -> Application {
    configure().refresh_database().create()
}

/// An application with one database, which has Spatie's tables, with teams.
pub fn create_with_teams() -> Application {
    with_teams().refresh_database().create()
}

pub fn configure() -> ApplicationBuilder {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, TenantRole>());
        })
}

pub fn with_teams() -> ApplicationBuilder {
    base()
        .with_env("PERMISSION_TEAMS", "true")
        .with_migrations(team_migrations())
        .with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<Account, TenantTeamRole>());
        })
}

fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(|config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database());
        })
}

/// The database of the application. `TENANT_ADAPTERS_TEST_DATABASE` holds the URL of a PostgreSQL,
/// MySQL, or MariaDB database. Without it, the connection gets a new, empty SQLite database.
pub fn database() -> ConnectionConfig {
    match std::env::var("TENANT_ADAPTERS_TEST_DATABASE") {
        Ok(url) => ConnectionConfig::new(url),
        Err(_) => memory(),
    }
}

/// A new, empty SQLite database in memory. Each connection of a pool would have its own, so the
/// pool has one.
pub fn memory() -> ConnectionConfig {
    let mut connection = ConnectionConfig::new("sqlite::memory:");
    connection.max_connections = 1;
    connection
}

pub fn tenant(id: &str) -> Current {
    Current::Tenant(Id::from(id))
}

/// The registrar of the application, of `R`.
pub async fn registrar<R: RoleModel>() -> laravel::Result<laravel::container::Inject<Registrar<R>>>
{
    laravel::resolve::<Registrar<R>>().await
}

/// A new row of `accounts`.
pub async fn new_account(email: &str) -> laravel::Result<Account> {
    let password = laravel::hash::make("secret").await?;
    laravel::model::create!(Account { email, password }).await
}

/// The account `id` in the guard `web`.
pub fn account(id: i64) -> Subject {
    Subject::new("account", id, "web")
}

/// The tenant and the name of each row of `table`, `roles` or `permissions`, in the order of the
/// tenants, then of the names. `""` is no tenant.
pub async fn rows(table: &str) -> laravel::Result<Vec<(String, String)>> {
    db::table(table)
        .select(["tenant_id", "name"])
        .order_by("tenant_id")
        .order_by("name")
        .get()
        .await
}

/// A row of `rows`.
pub fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

/// How many rows `table` holds.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// The error of the crate in `error`.
pub fn adapter(error: &laravel::Error) -> &redhaven_tenant_spatie_permission::Error {
    error
        .downcast_ref::<redhaven_tenant_spatie_permission::Error>()
        .unwrap_or_else(|| panic!("an error of the adapter, not: {error}"))
}

/// Whether `error` is Spatie's error that no role or no permission has the name.
pub fn does_not_exist(error: &laravel::Error) -> bool {
    matches!(
        error.downcast_ref::<spatie_permission::Error>(),
        Some(
            spatie_permission::Error::RoleDoesNotExist(..)
                | spatie_permission::Error::PermissionDoesNotExist(..)
        )
    )
}
