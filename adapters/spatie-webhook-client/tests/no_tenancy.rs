//! A program without a tenancy package, as most applications are. No crate of this test binary
//! submits a `Tenancy`. The binary enters a tenant itself, as no tenancy package would.

mod common;

use common::deployment::Deployment;
use common::*;
use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_webhook_client::{TenantWebhookCall, TenantWebhookCallModel};
use serde_json::json;
use spatie_laravel_webhook_client::{
    DatabaseWebhookCallModel, WebhookCall, WebhookCallModel, WebhookProcessor,
};

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

#[test]
fn the_program_has_no_tenancy_package_and_still_names_the_tenant_tables() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert!(redhaven_tenant_contract::tenancy().is_none());
    assert_eq!(tables, [("webhook_calls", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_only_work_in_a_tenant_has_a_tenant() -> laravel::Result<()> {
    let mut calls = Vec::new();
    for (scope, event) in [
        (tenant("acme"), "acme"),
        (Current::Central, "central"),
        (Current::Outside, "outside"),
    ] {
        calls.push(redhaven_tenant_contract::enter(scope, receive(event)).await?);
    }

    assert_eq!(
        rows().await?,
        [row("", "central"), row("", "outside"), row("acme", "acme")]
    );
    let mut seen = Vec::new();
    for scope in [tenant("acme"), Current::Central, Current::Outside] {
        let mut found = Vec::new();
        for call in &calls {
            let call = redhaven_tenant_contract::enter(
                scope.clone(),
                TenantWebhookCall::find(call.call.id),
            );
            if let Some(call) = call.await? {
                found.push(event(&call.call).to_owned());
            }
        }
        seen.push(found);
    }
    let none = vec!["central".to_owned(), "outside".to_owned()];
    assert_eq!(seen, [vec!["acme".to_owned()], none.clone(), none]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_a_tenant_s_id_still_has_1_to_63_characters()
-> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = redhaven_tenant_contract::enter(tenant(&id), receive("invalid"))
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter_in(&error), AdapterError::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
    }
    assert_eq!(count("webhook_calls").await?, 0);
    Ok(())
}

/// A model of calls that the script stores, finds, and prunes with: Spatie's, and the crate's.
trait Script: WebhookCallModel + Default + 'static {
    /// Whether the table has the tenant column.
    const TENANTS: bool;

    /// Spatie's call in the model's call.
    fn plain(call: &Self::Call) -> &WebhookCall;

    async fn find(id: i64) -> laravel::Result<Option<WebhookCall>>;

    async fn prune(delete_after_days: Option<u32>) -> laravel::Result<u64>;
}

impl Script for DatabaseWebhookCallModel {
    const TENANTS: bool = false;

    fn plain(call: &WebhookCall) -> &WebhookCall {
        call
    }

    async fn find(id: i64) -> laravel::Result<Option<WebhookCall>> {
        Ok(WebhookCall::find(id).await?)
    }

    async fn prune(delete_after_days: Option<u32>) -> laravel::Result<u64> {
        Ok(WebhookCall::prune(delete_after_days).await?)
    }
}

impl Script for TenantWebhookCallModel {
    const TENANTS: bool = true;

    fn plain(call: &TenantWebhookCall) -> &WebhookCall {
        &call.call
    }

    async fn find(id: i64) -> laravel::Result<Option<WebhookCall>> {
        Ok(TenantWebhookCall::find(id).await?.map(|found| found.call))
    }

    async fn prune(delete_after_days: Option<u32>) -> laravel::Result<u64> {
        TenantWebhookCall::prune(delete_after_days).await
    }
}

/// A call as text: each part that two runs of the same work share. Its key counts from `first`,
/// the key of the run's first call, because a sequence of PostgreSQL keeps its value after the
/// test's transaction. The times are new in each run.
fn seen(call: &WebhookCall, first: i64) -> String {
    let message = call.exception.as_ref().map(|error| &error["message"]);
    format!(
        "{} {} {} {:?} {} {:?} {:?}",
        call.id - first + 1,
        call.name,
        call.url,
        call.headers,
        call.payload,
        call.attachments,
        message,
    )
}

/// The same work through `M`: what each step returns, as text.
async fn script<M: Script>() -> laravel::Result<Vec<String>> {
    let mut seen_by = Vec::new();
    let one = receive_with(M::default(), "one").await?;
    let first = M::plain(&one).id;
    seen_by.push(seen(M::plain(&one), first));
    let two = receive_with(M::default(), "two").await?;
    seen_by.push(seen(M::plain(&two), first));
    let failed = WebhookProcessor::new(endpoint(), M::default(), Jobs::new(true))
        .process(request("three", "three"))
        .await
        .map(drop);
    seen_by.push(format!("{failed:?}"));

    for event in ["one", "three", "none"] {
        let exists = M::default().exists("stripe", "event", event).await?;
        seen_by.push(format!("{event} exists: {exists}"));
    }
    for id in [first, first + 2, first + 3] {
        let found = M::find(id).await?;
        seen_by.push(format!("{:?}", found.map(|call| seen(&call, first))));
    }
    let mut one = one;
    M::default()
        .save_exception(&mut one, Some(json!({ "message": "saved" })))
        .await?;
    seen_by.push(seen(M::plain(&one), first));
    let found = M::find(first).await?.expect("the call");
    seen_by.push(seen(&found, first));

    db::table("webhook_calls")
        .filter(db::col("id").eq(first))
        .update(db::values! { created_at: "2000-01-01 00:00:00.000000" })
        .await?;
    seen_by.push(format!("pruned {}", M::prune(None).await?));
    seen_by.push(format!("pruned {}", M::prune(Some(30)).await?));
    seen_by.push(format!("pruned {}", M::prune(Some(30)).await?));
    let left: Vec<i64> = db::table("webhook_calls").select(["id"]).get().await?;
    seen_by.push(format!("left {}", left.len()));
    Ok(seen_by)
}

/// The application's database, `app`, on the database of `deployment`, with nothing of Spatie's.
fn on(deployment: &Deployment) -> ApplicationBuilder {
    let url = deployment.url(60_000);
    base().with_config(move |config, _| {
        config
            .database
            .add_connection("app", ConnectionConfig::new(url.clone()));
    })
}

/// An application with Spatie alone: its provider runs its migration.
fn with_spatie_alone(deployment: &Deployment) -> Application {
    on(deployment)
        .with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider());
        })
        .create()
}

/// An application whose migration is `create_tables`.
fn with_the_crate(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
        })
        .create()
}

/// An application that ran Spatie's migration, then added the tenant column.
fn with_spatie_s_migrations(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(spatie_migrations())
        .with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider());
        })
        .create()
}

/// Runs the script of `M` in the application that `app` builds, with the work in `scope`, on a
/// new database of its own, `name`.
async fn run<M: Script>(
    name: &'static str,
    app: fn(&Deployment) -> Application,
    scope: Current,
) -> Vec<String> {
    let deployment = Deployment::new(name);
    Box::pin(deployment.run(app(&deployment), async || {
        let seen = Box::pin(redhaven_tenant_contract::enter(scope, script::<M>())).await?;
        if M::TENANTS {
            let tenants: Vec<String> = db::table("webhook_calls")
                .select(["tenant_id"])
                .get()
                .await?;
            assert!(tenants.iter().all(String::is_empty), "{tenants:?}");
        }
        Ok(seen)
    }))
    .await
}

#[laravel::test]
async fn without_a_tenancy_package_the_crate_does_the_work_of_spatie_alone() {
    let alone =
        run::<DatabaseWebhookCallModel>("parity_alone", with_spatie_alone, Current::Outside).await;
    let outside =
        run::<TenantWebhookCallModel>("parity_outside", with_the_crate, Current::Outside).await;
    let in_central =
        run::<TenantWebhookCallModel>("parity_central", with_the_crate, Current::Central).await;
    let on_spatie_s = run::<TenantWebhookCallModel>(
        "parity_migrated",
        with_spatie_s_migrations,
        Current::Outside,
    )
    .await;

    assert_eq!(alone.len(), 15, "{alone:#?}");
    assert!(alone[2].contains("the queue is down"), "{alone:#?}");
    assert_eq!(
        alone[3..6],
        [
            "one exists: true",
            "three exists: true",
            "none exists: false"
        ]
    );
    assert!(alone[6].starts_with("Some(\"1 stripe"), "{alone:#?}");
    assert!(alone[7].contains("the queue is down"), "{alone:#?}");
    assert_eq!(alone[8], "None");
    assert!(alone[10].ends_with("Some(String(\"saved\"))"), "{alone:#?}");
    assert_eq!(alone[11..], ["pruned 0", "pruned 1", "pruned 0", "left 2"]);
    assert_eq!(outside, alone);
    assert_eq!(in_central, alone);
    assert_eq!(on_spatie_s, alone);
}
