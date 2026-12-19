//! `redhaven-tenant-spatie-activitylog` with Tenantry, in each of Tenantry's two modes: one
//! database for all tenants, and a database for each tenant.

mod common;

use common::*;
use laravel::container::Inject;
use laravel::db;
use laravel::model::create;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_activitylog::{Error, TenantActivity, TenantActivityQuery};
use redhaven_tenantry::{TenantId, central, in_tenant, run, tenants};
use spatie_activitylog::{ModelActivityLog, ModelRef};

async fn logger() -> laravel::Result<Inject<ModelActivityLog<TenantActivity>>> {
    laravel::resolve::<ModelActivityLog<TenantActivity>>().await
}

/// Logs the activity `description` on the post `1`.
async fn log(description: &str) -> laravel::Result<()> {
    logger()
        .await?
        .activity()
        .performed_on(ModelRef::new("post", 1_i64))
        .log(description)
        .await?;
    Ok(())
}

/// The descriptions of the activities that the crate reads, in order.
async fn descriptions() -> laravel::Result<Vec<String>> {
    let logger = logger().await?;
    let activities = TenantActivityQuery::default().get(&logger).await?;
    Ok(activities
        .into_iter()
        .map(|activity| activity.description)
        .collect())
}

/// The tenant and the description of each row of `activity_log`, on the default connection, in
/// order. `""` is no tenant.
async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = db::table("activity_log")
        .select(["tenant_id", "description"])
        .get()
        .await?;
    rows.sort_unstable();
    Ok(rows)
}

fn row(tenant: &str, description: &str) -> (String, String) {
    (tenant.to_owned(), description.to_owned())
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
async fn run_as_two_tenants_gives_each_its_activities_and_central_its_own() {
    for mode in MODES {
        let deployment = Deployment::new("al_runs", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || log("acme")).await?;
                run(tenant_id("globex"), || log("globex")).await?;
                central(|| log("central")).await?;
                run(tenant_id("acme"), || async {
                    create!(Post { title: "Acme" }).await
                })
                .await?;

                assert_eq!(
                    run(tenant_id("acme"), descriptions).await?,
                    texts(&["acme", "created"])
                );
                assert_eq!(
                    run(tenant_id("globex"), descriptions).await?,
                    texts(&["globex"])
                );
                assert_eq!(central(descriptions).await?, texts(&["central"]));
                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    let all = [
                        row("", "central"),
                        row("acme", "acme"),
                        row("acme", "created"),
                        row("globex", "globex"),
                    ];
                    assert_eq!(in_central, all);
                } else {
                    assert_eq!(in_central, [row("", "central")]);
                    assert_eq!(
                        run(tenant_id("acme"), rows).await?,
                        [row("acme", "acme"), row("acme", "created")]
                    );
                }
                Ok(())
            })
            .await;
    }
}

/// A request logs a visit, and answers the descriptions that it reads, or the error.
async fn visit() -> String {
    let read = async || {
        log("visit").await?;
        descriptions().await
    };
    match read().await {
        Ok(descriptions) => descriptions.join(","),
        Err(error) => format!("{error}"),
    }
}

fn with_routes(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_routing(|routing, _| {
        routing.api(|route| {
            route.get("/visit", visit);
        });
    })
}

#[laravel::test]
async fn a_request_logs_and_reads_in_the_tenant_of_its_domain() {
    for mode in MODES {
        let deployment = Deployment::new("al_requests", mode);
        let app = deployment.app(with_routes);
        let client = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || log("acme")).await?;

                let acme = client.get("http://acme.test/api/visit").await;
                assert_eq!(acme.assert_ok().text(), "acme,visit");
                let globex = client.get("http://globex.test/api/visit").await;
                assert_eq!(globex.assert_ok().text(), "visit");
                let platform = client.get("http://app.test/api/visit").await;
                assert_eq!(platform.assert_ok().text(), "visit");
                Ok(())
            })
            .await;
    }
}

/// A job that gives the post `id` the title `title`, whose observer logs the update. With a tenant, it runs in
/// the tenant, through Tenantry's `in_tenant`.
#[derive(Queueable)]
struct RenamePost {
    id: i64,
    title: String,
    tenant_id: Option<TenantId>,
}

#[job(tries = 1)]
impl RenamePost {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        let mut post = Post::find_or_fail(self.id).await?;
        laravel::model::update!(post { title: self.title }).await?;
        Ok(())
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
async fn a_job_that_carries_its_tenant_logs_in_it_and_one_without_is_refused() {
    for mode in MODES {
        let deployment = Deployment::new("al_jobs", mode);
        let app = deployment.app(on_a_queue);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let id = run(tenant_id("acme"), || async {
                    let post = create!(Post { title: "Acme" }).await?;
                    laravel::queue::dispatch(RenamePost {
                        id: post.id,
                        title: "In the tenant".to_owned(),
                        tenant_id: redhaven_tenantry::id().ok(),
                    })
                    .await?;
                    Ok::<_, laravel::Error>(post.id)
                })
                .await?;
                run(tenant_id("acme"), || async {
                    laravel::queue::dispatch(RenamePost {
                        id,
                        title: "Outside".to_owned(),
                        tenant_id: None,
                    })
                    .await?;
                    Ok::<_, laravel::Error>(())
                })
                .await?;

                work(&worker).await;

                assert_eq!(
                    run(tenant_id("acme"), descriptions).await?,
                    texts(&["created", "updated"])
                );
                let failed: Vec<String> =
                    central(async || db::table("failed_jobs").select(["error"]).get().await)
                        .await?;
                assert_eq!(failed.len(), 1, "{failed:?}");
                let refused = match mode {
                    Mode::OneDatabase => Error::Outside.to_string(),
                    Mode::DatabaseForEachTenant => "No query results for model `Post`".to_owned(),
                };
                assert!(failed[0].contains(&refused), "{}", failed[0]);
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn tenantrys_spawn_keeps_the_tenant_and_the_framework_s_spawn_loses_it() {
    for mode in MODES {
        let deployment = Deployment::new("al_spawns", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || log("acme")).await?;

                let (kept, lost) = run(tenant_id("acme"), || async {
                    let kept = redhaven_tenantry::spawn(descriptions());
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the test shows that this spawn loses the tenant"
                    )]
                    let lost = laravel::task::spawn(descriptions());
                    Ok::<_, laravel::Error>((kept.await, lost.await))
                })
                .await?;

                assert_eq!(kept??, texts(&["acme"]));
                let error = lost?.expect_err("the task has no tenant");
                assert!(error.to_string().contains(&Error::Outside.to_string()));
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_command_that_cleans_the_log_runs_outside_every_tenant_and_is_refused() {
    for mode in MODES {
        let deployment = Deployment::new("al_clean", mode);
        let app = deployment.app(|app| app);
        let console = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || log("acme")).await?;

                let cleaned = console.command("activitylog:clean --days=1 --force").await;

                cleaned.assert_failed();
                let said = format!("{}{}", cleaned.output(), cleaned.error_output());
                assert!(said.contains(&Error::Outside.to_string()), "{said}");
                assert_eq!(
                    run(tenant_id("acme"), descriptions).await?,
                    texts(&["acme"])
                );
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_delete_of_a_tenant_deletes_its_activities() {
    for mode in MODES {
        let deployment = Deployment::new("al_deletes", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || log("acme")).await?;
                run(tenant_id("globex"), || log("globex")).await?;
                central(|| log("central")).await?;
                let each = mode == Mode::DatabaseForEachTenant;
                assert_eq!(
                    deployment.tenant_has_table("acme", "activity_log").await?,
                    each
                );

                tenants::delete(tenant_id("acme")).await?;

                assert!(!deployment.tenant_has_table("acme", "activity_log").await?);
                assert_eq!(
                    run(tenant_id("globex"), descriptions).await?,
                    texts(&["globex"])
                );
                assert_eq!(central(descriptions).await?, texts(&["central"]));
                let left = central(rows).await?;
                if each {
                    assert_eq!(left, [row("", "central")]);
                } else {
                    assert_eq!(left, [row("", "central"), row("globex", "globex")]);
                }
                Ok(())
            })
            .await;
    }
}

/// In one database, Tenantry runs work as a tenant that it deleted, and the work logs an activity
/// of the deleted tenant. `tests/lifecycle.rs` of the adapter has the fault, and its README says
/// so in its limits. With a database for each tenant, the work runs too, and finds no connection
/// to the tenant's database. This test fails once Tenantry refuses the work: then change the
/// scenario of the model, and the limit.
#[laravel::test]
async fn work_as_a_deleted_tenant_logs_its_activity_in_one_database_alone() {
    for mode in MODES {
        let deployment = Deployment::new("al_late", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                tenants::delete(tenant_id("acme")).await?;

                let late = run(tenant_id("acme"), || log("late")).await;

                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    late?;
                    assert_eq!(in_central, [row("acme", "late")]);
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
