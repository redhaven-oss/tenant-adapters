#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a part of this module"
)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use laravel::axum::body::Body;
use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Request;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::{Current, Id};
use redhaven_tenant_spatie_webhook_client::{TenantWebhookCall, TenantWebhookCallModel};
use serde_json::{Value, json};
use spatie_laravel_webhook_client::{
    DatabaseWebhookCallModel, Error, ProcessWebhookJob, SignatureValidator, WebhookCall,
    WebhookCallModel, WebhookConfig, WebhookProcessor,
};

pub mod deployment;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

/// An application with one database, which has the crate's table.
pub fn create() -> Application {
    configure().refresh_database().create()
}

/// An application whose migration is `create_tables`, with Spatie's provider.
pub fn configure() -> ApplicationBuilder {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
        })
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

/// A validator that accepts each request. Spatie's own validator checks the signature, and no
/// tenant changes what it does.
pub struct Trust;

impl SignatureValidator for Trust {
    fn is_valid(&self, _: &Request, _: &WebhookConfig) -> Result<bool, Error> {
        Ok(true)
    }
}

/// The endpoint `stripe`, whose validator accepts each request.
pub fn endpoint() -> WebhookConfig {
    let mut config = WebhookConfig::new("stripe", "secret");
    config.signature_validator = Arc::new(Trust);
    config
}

/// A webhook of the payload `{"event": event, "id": id}`.
pub fn request(event: &str, id: &str) -> Request {
    let body = json!({ "event": event, "id": id }).to_string();
    let request = laravel::axum::http::Request::builder()
        .method("POST")
        .uri("https://example.test/webhooks/stripe")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .expect("a request");
    Request::from_http(request)
}

/// A job that keeps each call that the processor dispatches, or fails each dispatch.
#[derive(Clone)]
pub struct Jobs<C> {
    pub calls: Arc<Mutex<Vec<C>>>,
    pub fails: bool,
}

impl<C> Jobs<C> {
    pub fn new(fails: bool) -> Self {
        Self {
            calls: Arc::default(),
            fails,
        }
    }

    /// The calls that the job kept, in order.
    pub fn kept(&self) -> Vec<C>
    where
        C: Clone,
    {
        self.calls.lock().expect("the calls").clone()
    }
}

#[async_trait]
impl<C: Send + Sync + 'static> ProcessWebhookJob<C> for Jobs<C> {
    async fn dispatch(&self, call: C) -> Result<(), Error> {
        if self.fails {
            return Err(Error::Custom("the queue is down".into()));
        }
        self.calls.lock().expect("the calls").push(call);
        Ok(())
    }
}

/// Receives the webhook `event` through Spatie's processor with `model`, and returns the call
/// that the job got.
pub async fn receive_with<M>(model: M, event: &str) -> Result<M::Call, Error>
where
    M: WebhookCallModel,
{
    let jobs = Jobs::new(false);
    drop(
        WebhookProcessor::new(endpoint(), model, jobs.clone())
            .process(request(event, event))
            .await?,
    );
    Ok(jobs.kept().pop().expect("a dispatched call"))
}

/// Receives the webhook `event` through Spatie's processor and the crate's model.
pub async fn receive(event: &str) -> Result<TenantWebhookCall, Error> {
    receive_with(TenantWebhookCallModel, event).await
}

/// Receives the webhook `event` through a job that fails.
pub async fn receive_failing(event: &str) -> Result<(), Error> {
    WebhookProcessor::new(endpoint(), TenantWebhookCallModel, Jobs::new(true))
        .process(request(event, event))
        .await
        .map(drop)
}

/// A row of `webhook_calls`.
#[derive(db::FromRow)]
pub struct Row {
    pub tenant_id: String,
    #[db(json)]
    pub payload: Value,
    #[db(json)]
    pub exception: Option<Value>,
}

/// Each row of `webhook_calls`.
pub async fn all() -> laravel::Result<Vec<Row>> {
    db::table("webhook_calls")
        .select(["tenant_id", "payload", "exception"])
        .get()
        .await
}

/// The tenant and the event of each row of `webhook_calls`, in order. `""` is no tenant.
pub async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = all()
        .await?
        .into_iter()
        .map(|found| {
            let event = found.payload["event"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            (found.tenant_id, event)
        })
        .collect();
    rows.sort_unstable();
    Ok(rows)
}

/// A row of `rows`.
pub fn row(tenant: &str, event: &str) -> (String, String) {
    (tenant.to_owned(), event.to_owned())
}

/// The event of a call.
pub fn event(call: &WebhookCall) -> &str {
    call.payload["event"].as_str().unwrap_or_default()
}

/// How many rows `table` holds.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// The crate's error.
pub type AdapterError = redhaven_tenant_spatie_webhook_client::Error;

/// The error of the crate in `error`: in the error itself, or in Spatie's `Error::Framework`.
pub fn adapter(error: &laravel::Error) -> &AdapterError {
    error
        .downcast_ref::<AdapterError>()
        .unwrap_or_else(|| panic!("an error of the adapter, not: {error}"))
}

/// The error of the crate in Spatie's `Error::Framework`.
pub fn adapter_in(error: &Error) -> &AdapterError {
    match error {
        Error::Framework(inner) => adapter(inner),
        _ => panic!("an error of the framework, not: {error}"),
    }
}

/// Whether Spatie's error holds the crate's `Error::Outside`.
pub fn is_outside(error: &Error) -> bool {
    matches!(adapter_in(error), AdapterError::Outside)
}
