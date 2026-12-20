//! `redhaven-tenant-spatie-tags` with Tenantry, in each of Tenantry's two modes: one database for
//! all tenants, and a database for each tenant.

mod common;

use common::*;
use laravel::model::create;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_tags::{Error, HasTenantTags, TenantTag, TenantTags};
use redhaven_tenantry::{TenantId, central, in_tenant, run, tenants};
use spatie_tags::{TagModel, Tags};

/// Spatie's `Tags` of the crate's model, in English.
fn tags() -> TenantTags {
    Tags::for_model::<TenantTag>("en").expect("`en` is a locale")
}

/// The English name of `tag`.
fn name(tag: &TenantTag) -> String {
    TenantTag::NAME.get(tag).0["en"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Finds or creates the tag `name` in the tenant of the work.
async fn tag(name: &str) -> laravel::Result<()> {
    tags().find_or_create(name, None).await?;
    Ok(())
}

/// The names of the tags that the crate reads, in their order.
async fn names() -> laravel::Result<Vec<String>> {
    let read = Tags::<TenantTag>::ordered().get().await?;
    Ok(read.iter().map(name).collect())
}

/// The names of the tags of the post `id` that the crate reads, in their order.
async fn names_of(id: i64) -> laravel::Result<Vec<String>> {
    let post = Post::find_or_fail(id).await?;
    let mut read: Vec<String> = post
        .tenant_taggable()
        .tags()
        .get()
        .await?
        .iter()
        .map(name)
        .collect();
    read.sort_unstable();
    Ok(read)
}

/// Creates the post `title`, and gives it the tags `names`.
async fn tagged(title: &str, names: &[&str]) -> laravel::Result<i64> {
    let post = create!(Post { title }).await?;
    post.tenant_taggable()
        .attach_names(&tags(), names, None)
        .await?;
    Ok(post.id)
}

/// The tenant and the English name of each row of `tags`, on the default connection, in order.
/// `""` is no tenant.
async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = TenantTag::query()
        .get()
        .await?
        .iter()
        .map(|tag| (tag.tenant_id.clone(), name(tag)))
        .collect();
    rows.sort_unstable();
    Ok(rows)
}

fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

/// How many rows `taggables` holds, on the default connection.
async fn assignments() -> laravel::Result<u64> {
    laravel::db::table("taggables").count().await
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
async fn run_as_two_tenants_gives_each_its_tags_and_central_its_own() {
    for mode in MODES {
        let deployment = Deployment::new("tg_runs", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                let acme = run(tenant_id("acme"), || tagged("Acme", &["rust", "acme"])).await?;
                let globex = run(tenant_id("globex"), || tagged("Globex", &["rust"])).await?;
                central(|| tag("central")).await?;

                assert_eq!(
                    run(tenant_id("acme"), names).await?,
                    texts(&["rust", "acme"])
                );
                assert_eq!(
                    run(tenant_id("acme"), || names_of(acme)).await?,
                    texts(&["acme", "rust"])
                );
                assert_eq!(
                    run(tenant_id("globex"), || names_of(globex)).await?,
                    texts(&["rust"])
                );
                assert_eq!(central(names).await?, texts(&["central"]));
                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    let all = [
                        row("", "central"),
                        row("acme", "acme"),
                        row("acme", "rust"),
                        row("globex", "rust"),
                    ];
                    assert_eq!(in_central, all);
                    assert_eq!(central(assignments).await?, 3);
                } else {
                    assert_eq!(in_central, [row("", "central")]);
                    assert_eq!(central(assignments).await?, 0);
                    assert_eq!(
                        run(tenant_id("acme"), rows).await?,
                        [row("acme", "acme"), row("acme", "rust")]
                    );
                }
                Ok(())
            })
            .await;
    }
}

/// A request finds or creates the tag `visit`, and answers the names that it reads, or the error.
async fn visit() -> String {
    let read = async || {
        tag("visit").await?;
        names().await
    };
    match read().await {
        Ok(names) => names.join(","),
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
async fn a_request_tags_and_reads_in_the_tenant_of_its_domain() {
    for mode in MODES {
        let deployment = Deployment::new("tg_requests", mode);
        let app = deployment.app(with_routes);
        let client = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || tag("acme")).await?;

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

/// A job that gives the post `id` the tag `name`. With a tenant, it runs in the tenant, through
/// Tenantry's `in_tenant`.
#[derive(Queueable)]
struct TagPost {
    id: i64,
    name: String,
    tenant_id: Option<TenantId>,
}

#[job(tries = 1)]
impl TagPost {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        let post = Post::find_or_fail(self.id).await?;
        post.tenant_taggable()
            .attach_names(&tags(), &[self.name.as_str()], None)
            .await?;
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
async fn a_job_that_carries_its_tenant_tags_in_it_and_one_without_is_refused() {
    for mode in MODES {
        let deployment = Deployment::new("tg_jobs", mode);
        let app = deployment.app(on_a_queue);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let id = run(tenant_id("acme"), || async {
                    let post = create!(Post { title: "Acme" }).await?;
                    laravel::queue::dispatch(TagPost {
                        id: post.id,
                        name: "in the tenant".to_owned(),
                        tenant_id: redhaven_tenantry::id().ok(),
                    })
                    .await?;
                    Ok::<_, laravel::Error>(post.id)
                })
                .await?;
                run(tenant_id("acme"), || async {
                    laravel::queue::dispatch(TagPost {
                        id,
                        name: "outside".to_owned(),
                        tenant_id: None,
                    })
                    .await?;
                    Ok::<_, laravel::Error>(())
                })
                .await?;

                work(&worker).await;

                assert_eq!(
                    run(tenant_id("acme"), || names_of(id)).await?,
                    texts(&["in the tenant"])
                );
                assert_eq!(
                    central(rows).await?.len(),
                    usize::from(mode == Mode::OneDatabase)
                );
                let failed: Vec<String> = central(async || {
                    laravel::db::table("failed_jobs")
                        .select(["error"])
                        .get()
                        .await
                })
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
        let deployment = Deployment::new("tg_spawns", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || tag("acme")).await?;

                let (kept, lost) = run(tenant_id("acme"), || async {
                    let kept = redhaven_tenantry::spawn(names());
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the test shows that this spawn loses the tenant"
                    )]
                    let lost = laravel::task::spawn(tag("lost"));
                    Ok::<_, laravel::Error>((kept.await, lost.await))
                })
                .await?;

                assert_eq!(kept??, texts(&["acme"]));
                let error = lost?.expect_err("the task has no tenant");
                assert!(error.to_string().contains(&Error::Outside.to_string()));
                assert_eq!(run(tenant_id("acme"), names).await?, texts(&["acme"]));
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_delete_of_a_tenant_deletes_its_tags_and_their_assignments() {
    for mode in MODES {
        let deployment = Deployment::new("tg_deletes", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || tagged("Acme", &["acme"])).await?;
                let globex = run(tenant_id("globex"), || tagged("Globex", &["globex"])).await?;
                central(|| tag("central")).await?;
                let each = mode == Mode::DatabaseForEachTenant;
                assert_eq!(deployment.tenant_has_table("acme", "tags").await?, each);

                tenants::delete(tenant_id("acme")).await?;

                assert!(!deployment.tenant_has_table("acme", "tags").await?);
                assert!(!deployment.tenant_has_table("acme", "taggables").await?);
                assert_eq!(
                    run(tenant_id("globex"), || names_of(globex)).await?,
                    texts(&["globex"])
                );
                assert_eq!(central(names).await?, texts(&["central"]));
                let left = central(rows).await?;
                if each {
                    assert_eq!(left, [row("", "central")]);
                    assert_eq!(central(assignments).await?, 0);
                } else {
                    assert_eq!(left, [row("", "central"), row("globex", "globex")]);
                    assert_eq!(central(assignments).await?, 1);
                }
                Ok(())
            })
            .await;
    }
}

/// In one database, Tenantry runs work as a tenant that it deleted, and the work creates a tag of
/// the deleted tenant. `tests/lifecycle.rs` of the adapter has the fault, and its README says so in
/// its limits. With a database for each tenant, the work runs too, and finds no connection to the
/// tenant's database. This test fails once Tenantry refuses the work: then change the scenario of
/// the model, and the limit.
#[laravel::test]
async fn work_as_a_deleted_tenant_creates_its_tag_in_one_database_alone() {
    for mode in MODES {
        let deployment = Deployment::new("tg_late", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                tenants::delete(tenant_id("acme")).await?;

                let late = run(tenant_id("acme"), || tag("late")).await;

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
