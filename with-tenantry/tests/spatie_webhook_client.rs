//! `redhaven-tenant-spatie-webhook-client` with Tenantry, in each of Tenantry's two modes: one
//! database for all tenants, and a database for each tenant.

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use laravel::axum::body::Body;
use laravel::http::{Request, Response};
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_webhook_client::{Error, TenantWebhookCall, TenantWebhookCallModel};
use redhaven_tenantry::{TenantId, central, in_tenant, run, tenants};
use serde_json::{Value, json};
use spatie_laravel_webhook_client::{
    QueuedJob, SignatureValidator, WebhookConfig, WebhookProcessor,
};

/// The events that `ProcessPayment` handled, each with the tenant of the call that it found.
static HANDLED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Takes the calls of `HANDLED` whose events start with `prefix`, in order. Each test has its
/// own prefix, and takes its calls after each mode.
fn handled(prefix: &str) -> Vec<(String, String)> {
    let mut all = HANDLED.lock().unwrap();
    let (mut handled, others): (Vec<_>, Vec<_>) = all
        .drain(..)
        .partition(|(_, event)| event.starts_with(prefix));
    *all = others;
    handled.sort_unstable();
    handled
}

/// A validator that accepts each request. Spatie's own validator checks the signature, and no
/// tenant changes what it does.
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

/// The endpoint `stripe`, whose validator accepts each request.
fn endpoint() -> WebhookConfig {
    let mut config = WebhookConfig::new("stripe", "secret");
    config.signature_validator = Arc::new(Trust);
    config
}

/// The application's job of a call, as the crate's README writes it: it carries the call's ID
/// and the call's tenant, and finds the call again in its tenant.
#[derive(Queueable)]
struct ProcessPayment {
    call_id: i64,
    tenant_id: Option<TenantId>,
}

#[job(tries = 1)]
impl ProcessPayment {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        let call = TenantWebhookCall::find(self.call_id)
            .await?
            .ok_or_else(|| laravel::Error::msg("the call is gone"))?;
        let event = call.call.payload["event"].as_str().unwrap_or_default();
        HANDLED
            .lock()
            .unwrap()
            .push((call.tenant_id.clone(), event.to_owned()));
        Ok(())
    }
}

/// Spatie's processor with the crate's model, whose job carries the call's tenant, or none.
fn processor(
    with_tenant: bool,
) -> WebhookProcessor<
    TenantWebhookCallModel,
    QueuedJob<impl Fn(TenantWebhookCall) -> ProcessPayment + Send + Sync>,
> {
    let job = QueuedJob::new(move |call: TenantWebhookCall| ProcessPayment {
        call_id: call.call.id,
        tenant_id: if with_tenant {
            call.tenant_id.parse().ok()
        } else {
            None
        },
    });
    WebhookProcessor::new(endpoint(), TenantWebhookCallModel, job)
}

/// A webhook of the payload `{"event": event}`.
fn request(event: &str) -> Request {
    let body = json!({ "event": event }).to_string();
    let request = laravel::axum::http::Request::builder()
        .method("POST")
        .uri("https://app.test/api/webhooks/stripe")
        .header("content-type", "application/json")
        .body(Body::from(body))
        .unwrap();
    Request::from_http(request)
}

/// Receives the webhook `event` in the tenant of the work, through a job that carries the tenant.
async fn receive(event: &str) -> laravel::Result<()> {
    drop(processor(true).process(request(event)).await?);
    Ok(())
}

/// The event of each call that the crate finds by the IDs `ids`, in the tenant of the work.
async fn found(ids: &[i64]) -> laravel::Result<Vec<String>> {
    let mut found = Vec::new();
    for &id in ids {
        if let Some(call) = TenantWebhookCall::find(id).await? {
            found.push(event(&call.call.payload));
        }
    }
    Ok(found)
}

fn event(payload: &Value) -> String {
    payload["event"].as_str().unwrap_or_default().to_owned()
}

/// A row of `webhook_calls`.
#[derive(laravel::db::FromRow)]
struct Call {
    tenant_id: String,
    id: i64,
    #[db(json)]
    payload: Value,
}

/// The tenant and the event of each row of `webhook_calls`, on the default connection, in order.
/// `""` is no tenant.
async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let calls: Vec<Call> = laravel::db::table("webhook_calls").get().await?;
    let mut rows: Vec<_> = calls
        .into_iter()
        .map(|call| (call.tenant_id, event(&call.payload)))
        .collect();
    rows.sort_unstable();
    Ok(rows)
}

fn row(tenant: &str, event: &str) -> (String, String) {
    (tenant.to_owned(), event.to_owned())
}

/// The IDs of the rows of `webhook_calls`, on the default connection.
async fn ids() -> laravel::Result<Vec<i64>> {
    let calls: Vec<Call> = laravel::db::table("webhook_calls").get().await?;
    Ok(calls.into_iter().map(|call| call.id).collect())
}

/// The event of each call that the crate finds by the ID of a row of the default connection, in
/// the tenant of the work.
async fn found_here() -> laravel::Result<Vec<String>> {
    found(&ids().await?).await
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

async fn create_acme_and_globex() -> laravel::Result<()> {
    for tenant in ["acme", "globex"] {
        let domain = format!("{tenant}.test");
        tenants::create()
            .id(tenant_id(tenant))
            .domain(&domain)
            .await?;
    }
    Ok(())
}

#[laravel::test]
async fn run_as_two_tenants_gives_each_its_calls_and_central_its_own() {
    for mode in MODES {
        let deployment = Deployment::new("wh_runs", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || receive("wh_runs acme")).await?;
                run(tenant_id("globex"), || receive("wh_runs globex")).await?;
                central(|| receive("wh_runs central")).await?;

                let mut each = central(ids).await?;
                each.extend(run(tenant_id("acme"), ids).await?);
                each.extend(run(tenant_id("globex"), ids).await?);
                each.sort_unstable();
                each.dedup();
                assert_eq!(
                    run(tenant_id("acme"), || found(&each)).await?,
                    texts(&["wh_runs acme"])
                );
                assert_eq!(
                    run(tenant_id("globex"), || found(&each)).await?,
                    texts(&["wh_runs globex"])
                );
                assert_eq!(central(|| found(&each)).await?, texts(&["wh_runs central"]));
                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    let all = [
                        row("", "wh_runs central"),
                        row("acme", "wh_runs acme"),
                        row("globex", "wh_runs globex"),
                    ];
                    assert_eq!(in_central, all);
                } else {
                    assert_eq!(in_central, [row("", "wh_runs central")]);
                    assert_eq!(
                        run(tenant_id("acme"), rows).await?,
                        [row("acme", "wh_runs acme")]
                    );
                }
                assert_eq!(
                    handled("wh_runs"),
                    [
                        row("", "wh_runs central"),
                        row("acme", "wh_runs acme"),
                        row("globex", "wh_runs globex"),
                    ],
                    "the queue `sync` runs each job at once, in the scope of its dispatch"
                );
                Ok(())
            })
            .await;
    }
}

/// A job without its tenant, on the queue `sync`, runs at once in the tenant of its dispatch. With
/// a database for each tenant, it starts on the application's database, and Tenantry refuses its
/// find of the call there.
#[laravel::test]
async fn a_job_without_its_tenant_on_the_queue_sync_finds_its_call_only_in_one_database() {
    for mode in MODES {
        let deployment = Deployment::new("wh_sync", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                let process = || async {
                    match processor(false).process(request("wh_sync acme")).await {
                        Ok(response) => {
                            drop(response);
                            Ok(())
                        }
                        Err(spatie_laravel_webhook_client::Error::Framework(error)) => Err(error),
                        Err(error) => panic!("{error}"),
                    }
                };
                let processed = run(tenant_id("acme"), process).await;
                if mode == Mode::OneDatabase {
                    processed?;
                    assert_eq!(handled("wh_sync"), [row("acme", "wh_sync acme")]);
                    return Ok(());
                }
                let error =
                    processed.expect_err("the job finds its call on the application's database");
                assert!(
                    matches!(
                        error.downcast_ref::<redhaven_tenantry::Error>(),
                        Some(redhaven_tenantry::Error::LostTenantDatabase { .. })
                    ),
                    "{error}"
                );
                assert_eq!(handled("wh_sync"), []);
                Ok(())
            })
            .await;
    }
}

/// The webhook route: Spatie's processor, in the tenant of the request's domain.
async fn webhook(request: Request) -> Result<Response, spatie_laravel_webhook_client::Error> {
    processor(true).process(request).await
}

fn with_routes(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_routing(|routing, _| {
        routing.api(|route| {
            route.post("/webhooks/stripe", webhook);
        });
    })
}

#[laravel::test]
async fn a_webhook_request_stores_its_call_in_the_tenant_of_its_domain() {
    for mode in MODES {
        let deployment = Deployment::new("wh_requests", mode);
        let app = deployment.app(with_routes);
        let client = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;

                for (host, event) in [
                    ("acme.test", "wh_requests acme"),
                    ("globex.test", "wh_requests globex"),
                    ("app.test", "wh_requests central"),
                ] {
                    let url = format!("http://{host}/api/webhooks/stripe");
                    let response = client.post(&url).json(json!({ "event": event })).await;
                    response.assert_ok();
                }

                assert_eq!(
                    run(tenant_id("acme"), found_here).await?,
                    texts(&["wh_requests acme"])
                );
                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    assert_eq!(in_central.len(), 3, "{in_central:?}");
                } else {
                    assert_eq!(in_central, [row("", "wh_requests central")]);
                }
                assert_eq!(
                    handled("wh_requests"),
                    [
                        row("", "wh_requests central"),
                        row("acme", "wh_requests acme"),
                        row("globex", "wh_requests globex"),
                    ]
                );
                Ok(())
            })
            .await;
    }
}

/// The application on the queue `database`, whose worker runs each job outside every tenant.
fn on_a_queue(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_env("QUEUE_CONNECTION", "database")
        .with_env("DB_QUEUE_CONNECTION", "app")
        .with_env("DB_QUEUE_FAILED_CONNECTION", "app")
}

async fn work(worker: &Application) {
    worker
        .command("queue:work --stop-when-empty --sleep=0")
        .await
        .assert_successful();
}

#[laravel::test]
async fn a_job_that_carries_its_tenant_finds_its_call_and_one_without_is_refused() {
    for mode in MODES {
        let deployment = Deployment::new("wh_jobs", mode);
        let app = deployment.app(on_a_queue);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || receive("wh_jobs in the tenant")).await?;
                run(tenant_id("acme"), || async {
                    drop(processor(false).process(request("wh_jobs outside")).await?);
                    Ok::<_, laravel::Error>(())
                })
                .await?;

                work(&worker).await;

                assert_eq!(handled("wh_jobs"), [row("acme", "wh_jobs in the tenant")]);
                let failed: Vec<String> = central(async || {
                    laravel::db::table("failed_jobs")
                        .select(["error"])
                        .get()
                        .await
                })
                .await?;
                assert_eq!(failed.len(), 1, "{failed:?}");
                assert!(
                    failed[0].contains(&Error::Outside.to_string()),
                    "{}",
                    failed[0]
                );
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn tenantrys_spawn_keeps_the_tenant_and_the_framework_s_spawn_loses_it() {
    for mode in MODES {
        let deployment = Deployment::new("wh_spawns", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || receive("wh_spawns acme")).await?;

                let (kept, lost) = run(tenant_id("acme"), || async {
                    let kept = redhaven_tenantry::spawn(found_here());
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the test shows that this spawn loses the tenant"
                    )]
                    let lost = laravel::task::spawn(receive("wh_spawns lost"));
                    Ok::<_, laravel::Error>((kept.await, lost.await))
                })
                .await?;

                assert_eq!(kept??, texts(&["wh_spawns acme"]));
                let error = lost?.expect_err("the task has no tenant");
                assert!(
                    error.to_string().contains(&Error::Outside.to_string()),
                    "{error}"
                );
                assert_eq!(
                    run(tenant_id("acme"), rows).await?,
                    [row("acme", "wh_spawns acme")]
                );
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_delete_of_a_tenant_deletes_its_calls() {
    for mode in MODES {
        let deployment = Deployment::new("wh_deletes", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || receive("wh_deletes acme")).await?;
                run(tenant_id("globex"), || receive("wh_deletes globex")).await?;
                central(|| receive("wh_deletes central")).await?;
                let each = mode == Mode::DatabaseForEachTenant;
                assert_eq!(
                    deployment.tenant_has_table("acme", "webhook_calls").await?,
                    each
                );

                tenants::delete(tenant_id("acme")).await?;

                assert!(!deployment.tenant_has_table("acme", "webhook_calls").await?);
                assert_eq!(
                    run(tenant_id("globex"), found_here).await?,
                    texts(&["wh_deletes globex"])
                );
                let left = central(rows).await?;
                if each {
                    assert_eq!(left, [row("", "wh_deletes central")]);
                } else {
                    assert_eq!(
                        left,
                        [
                            row("", "wh_deletes central"),
                            row("globex", "wh_deletes globex")
                        ]
                    );
                }
                Ok(())
            })
            .await;
    }
}

/// Makes each call of the default connection older than a year.
async fn age_each_call() -> laravel::Result<()> {
    laravel::db::table("webhook_calls")
        .update(laravel::db::values! { created_at: "2000-01-01 00:00:00.000000" })
        .await?;
    Ok(())
}

/// Spatie's command runs in no tenant, and prunes with Spatie's `WebhookCall::prune`: in one
/// database, the old calls of each tenant; with a database for each tenant, central's alone. The
/// crate's `TenantWebhookCall::prune` prunes in each tenant.
#[laravel::test]
async fn spatie_s_prune_command_prunes_the_database_of_central_and_the_crate_s_each_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("wh_prunes", mode);
        let app = deployment.app(|app| app);
        let console = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || receive("wh_prunes acme")).await?;
                run(tenant_id("globex"), || receive("wh_prunes globex")).await?;
                central(|| receive("wh_prunes central")).await?;
                central(age_each_call).await?;
                run(tenant_id("acme"), age_each_call).await?;
                run(tenant_id("globex"), age_each_call).await?;

                console
                    .command("webhook-client:prune")
                    .await
                    .assert_successful();

                assert_eq!(central(rows).await?, []);
                if mode == Mode::OneDatabase {
                    return Ok(());
                }
                let pruned = run(tenant_id("acme"), || TenantWebhookCall::prune(Some(30))).await?;
                assert_eq!(pruned, 1);
                assert_eq!(run(tenant_id("acme"), found_here).await?, texts(&[]));
                assert_eq!(
                    run(tenant_id("globex"), found_here).await?,
                    texts(&["wh_prunes globex"])
                );
                Ok(())
            })
            .await;
    }
}

/// In one database, Tenantry runs work as a tenant that it deleted, and the work stores a call of
/// the deleted tenant. `tests/lifecycle.rs` of the adapter has the fault, and its README says so in
/// its limits. With a database for each tenant, the work runs too, and finds no connection to the
/// tenant's database. This test fails once Tenantry refuses the work: then change the scenario of
/// the model, and the limit.
#[laravel::test]
async fn work_as_a_deleted_tenant_stores_its_call_in_one_database_alone() {
    for mode in MODES {
        let deployment = Deployment::new("wh_late", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                tenants::delete(tenant_id("acme")).await?;

                let late = run(tenant_id("acme"), || receive("wh_late")).await;

                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    late?;
                    assert_eq!(in_central, [row("acme", "wh_late")]);
                } else {
                    let error = late.expect_err("the work finds no database");
                    assert!(error.to_string().contains("tenant_acme"), "{error}");
                    assert_eq!(in_central, []);
                }
                Ok(())
            })
            .await;
    }
}
