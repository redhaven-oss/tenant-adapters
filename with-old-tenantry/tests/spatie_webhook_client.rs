//! `redhaven-tenant-spatie-webhook-client` in an application with Tenantry 0.12.0, from
//! crates.io. That Tenantry says nothing through `redhaven-tenant-contract`, so the adapter sees no tenancy
//! package. Its provider sets the config section `redhaven_tenantry::Tenancy`, and the adapter
//! tells it by that.

use std::sync::{Arc, Mutex};

use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Request;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_webhook_client::{Error, TenantWebhookCall, TenantWebhookCallModel};
use redhaven_tenantry::{TenantId, TenantryServiceProvider};
use spatie_laravel_webhook_client::{
    SignatureValidator, WebhookCallLookup, WebhookCallModel, WebhookConfig,
};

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
            providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
        })
        .create()
}

fn without_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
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

/// A validator that accepts each request.
struct Trust;

impl SignatureValidator for Trust {
    fn is_valid(
        &self,
        _: &Request,
        _: &WebhookConfig,
    ) -> Result<bool, spatie_laravel_webhook_client::Error> {
        Ok(true)
    }
}

/// Stores the webhook `{"event": "paid"}` with the adapter's model, and returns its call.
async fn store() -> laravel::Result<TenantWebhookCall> {
    let mut config = WebhookConfig::new("stripe", "secret");
    config.signature_validator = Arc::new(Trust);
    let mut request = Request::from_http(
        laravel::axum::http::Request::builder()
            .method("POST")
            .uri("https://app.test/webhooks/stripe")
            .header("content-type", "application/json")
            .body(laravel::axum::body::Body::from(r#"{"event":"paid"}"#))
            .unwrap(),
    );
    request.load_input().await?;
    Ok(TenantWebhookCallModel
        .store_webhook(&config, &request, &[])
        .await?)
}

/// How many calls the adapter finds, by the ID `1`.
async fn found() -> laravel::Result<usize> {
    Ok(usize::from(TenantWebhookCall::find(1).await?.is_some()))
}

/// Whether `error` holds the crate's error that names Tenantry, and its fix: in the error itself,
/// or in Spatie's `Error::Framework`.
fn is_old_tenantry(error: &laravel::Error) -> bool {
    let held = error.downcast_ref::<Error>().or_else(|| match error
        .downcast_ref::<spatie_laravel_webhook_client::Error>(
    )? {
        spatie_laravel_webhook_client::Error::Framework(inner) => inner.downcast_ref(),
        _ => None,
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
async fn with_the_provider_of_tenantry_0_12_0_each_work_stops_before_its_sql() -> laravel::Result<()>
{
    let attempts = attempts();
    let mut call = TenantWebhookCall {
        tenant_id: String::new(),
        call: spatie_laravel_webhook_client::WebhookCall {
            id: 1,
            name: "stripe".into(),
            url: String::new(),
            headers: std::collections::BTreeMap::new(),
            payload: serde_json::json!({}),
            attachments: None,
            exception: None,
            created_at: String::new(),
            updated_at: String::new(),
        },
    };

    let done = [
        store().await.map(drop),
        TenantWebhookCall::find(1).await.map(drop),
        TenantWebhookCall::prune(Some(30)).await.map(drop),
        TenantWebhookCallModel
            .exists("stripe", "event", "paid")
            .await
            .map(drop)
            .map_err(laravel::Error::from),
        TenantWebhookCallModel
            .save_exception(&mut call, None)
            .await
            .map_err(laravel::Error::from),
        redhaven_tenantry::run(tenant("acme"), async || store().await.map(drop)).await,
    ];

    for done in done {
        let error = done.expect_err("the adapter stops the work");
        assert!(is_old_tenantry(&error), "{error}");
    }
    let reached: Vec<_> = attempts
        .lock()
        .unwrap()
        .iter()
        .filter(|sql| sql.contains("webhook_calls"))
        .cloned()
        .collect();
    assert_eq!(reached, Vec::<String>::new());
    assert_eq!(db::table("webhook_calls").count().await?, 0);
    Ok(())
}

#[laravel::test(app = without_the_provider)]
async fn without_its_provider_tenantry_0_12_0_runs_work_in_tenants_that_share_each_call()
-> laravel::Result<()> {
    redhaven_tenantry::run(tenant("acme"), store).await?;

    let in_globex = redhaven_tenantry::run(tenant("globex"), found).await?;

    assert_eq!(in_globex, 1);
    let rows: Vec<(String,)> = db::table("webhook_calls")
        .select(["tenant_id"])
        .get()
        .await?;
    assert_eq!(rows, [(String::new(),)]);
    Ok(())
}
