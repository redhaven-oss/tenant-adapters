#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a part of this module"
)]

use laravel::config::database::ConnectionConfig;
use laravel::container::Inject;
use laravel::db;
use laravel::event::Dispatcher;
use laravel::foundation::ApplicationBuilder;
use laravel::model::model;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::{Current, Id};
use redhaven_tenant_spatie_activitylog::{TenantActivity, TenantActivityQuery};
use spatie_activitylog::{Activity, ActivityModel, LogOptions, ModelActivityLog, ModelRef};

pub mod deployment;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

/// An article, whose creates, updates, and deletes Spatie's observers log.
#[model(morph = "article")]
pub struct Article {
    pub id: i64,
    pub title: String,
}

impl ActivityModel for Article {
    fn get_activitylog_options(&self) -> LogOptions {
        LogOptions::defaults().log_only(["title"])
    }
}

/// An application with one database, which has Spatie's table and the articles.
pub fn create() -> Application {
    configure().refresh_database().create()
}

/// An application whose logger writes `TenantActivity`, and whose migration is `create_tables`.
pub fn configure() -> ApplicationBuilder {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(
                spatie_activitylog::service_provider_with_model::<TenantActivity>()
                    .without_migrations(),
            );
        })
        .with_events(|events, _| observe(events))
}

/// Spatie's observers of the articles, which log in `TenantActivity`.
pub fn observe(events: &mut Dispatcher) {
    spatie_activitylog::observe_with_model::<Article, TenantActivity>(events);
}

/// An application with one database, and nothing of Spatie's.
pub fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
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

/// The application's logger, which writes `TenantActivity`.
pub async fn logger() -> laravel::Result<Inject<ModelActivityLog<TenantActivity>>> {
    laravel::resolve::<ModelActivityLog<TenantActivity>>().await
}

/// The article `id`, the subject of activities.
pub fn article(id: i64) -> ModelRef {
    ModelRef::new("article", id)
}

/// Logs the activity `description` on the article `id`.
pub async fn log(id: i64, description: &str) -> spatie_activitylog::Result<Option<i64>> {
    logger()
        .await?
        .activity()
        .performed_on(article(id))
        .log(description)
        .await
}

/// The activities that the crate's query reads, with the logger of the application.
pub async fn read(query: TenantActivityQuery) -> spatie_activitylog::Result<Vec<Activity>> {
    query.get(&*logger().await?).await
}

/// The description of each activity that the crate's query reads, in order.
pub async fn descriptions() -> spatie_activitylog::Result<Vec<String>> {
    let activities = read(TenantActivityQuery::default()).await?;
    Ok(activities
        .into_iter()
        .map(|activity| activity.description)
        .collect())
}

/// The tenant and the description of each row of `activity_log`, in the order of the tenants,
/// then of the descriptions. `""` is no tenant.
pub async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = db::table("activity_log")
        .select(["tenant_id", "description"])
        .get()
        .await?;
    rows.sort_unstable();
    Ok(rows)
}

/// A row of `rows`.
pub fn row(tenant: &str, description: &str) -> (String, String) {
    (tenant.to_owned(), description.to_owned())
}

/// How many rows `table` holds.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// The crate's error.
pub type AdapterError = redhaven_tenant_spatie_activitylog::Error;

/// An error that holds the crate's error: the framework's, or Spatie's, whose `Error::Framework`
/// holds the framework's.
pub trait Holds {
    /// The crate's error in `self`.
    fn held(&self) -> Option<&AdapterError>;
}

impl Holds for laravel::Error {
    fn held(&self) -> Option<&AdapterError> {
        self.downcast_ref::<AdapterError>()
            .or_else(|| self.downcast_ref::<spatie_activitylog::Error>()?.held())
    }
}

impl Holds for spatie_activitylog::Error {
    fn held(&self) -> Option<&AdapterError> {
        match self {
            Self::Framework(error) => error.held(),
            _ => None,
        }
    }
}

/// The error of the crate in `error`.
pub fn adapter(error: &(impl Holds + std::fmt::Display)) -> &AdapterError {
    error
        .held()
        .unwrap_or_else(|| panic!("an error of the adapter, not: {error}"))
}

/// Whether the crate's error in `error` is `Error::Outside`.
pub fn is_outside(error: &(impl Holds + std::fmt::Display)) -> bool {
    matches!(adapter(error), AdapterError::Outside)
}
