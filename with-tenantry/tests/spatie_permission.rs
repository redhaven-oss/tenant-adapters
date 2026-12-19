//! `redhaven-tenant-spatie-permission` with Tenantry, in each of Tenantry's two modes: one
//! database for all tenants, and a database for each tenant.

mod common;

use std::sync::Mutex;

use common::*;
use laravel::db;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_permission::{Error, TenantRole};
use redhaven_tenantry::{TenantId, central, in_tenant, run, tenants};
use spatie_permission::{PermissionModel, Registrar, Subject};

async fn registrar() -> laravel::Result<laravel::container::Inject<Registrar<TenantRole>>> {
    laravel::resolve::<Registrar<TenantRole>>().await
}

fn account(id: i64) -> Subject {
    Subject::new("account", id, "web")
}

/// Gives the account `1` the role `role`, which has the permission `edit articles`.
async fn grant(role: &'static str) -> laravel::Result<()> {
    let registrar = registrar().await?;
    let permission = registrar
        .find_or_create_permission("edit articles", "web")
        .await?;
    let found = registrar.find_or_create_role(role, "web", None).await?;
    registrar
        .role(&found)
        .await?
        .give_permission_to(permission.identifier())
        .await?;
    registrar.user(account(1))?.assign_role(role).await
}

/// The role names of the account `1`, and whether it may edit articles.
async fn seen() -> laravel::Result<(Vec<String>, bool)> {
    let registrar = registrar().await?;
    let user = registrar.user(account(1))?;
    Ok((
        user.get_role_names().await?,
        user.can("edit articles").await?,
    ))
}

/// The tenant and the name of each role, on the default connection, in the order of the tenants,
/// then of the names. `""` is no tenant.
async fn roles() -> laravel::Result<Vec<(String, String)>> {
    db::table("roles")
        .select(["tenant_id", "name"])
        .order_by("tenant_id")
        .order_by("name")
        .get()
        .await
}

/// How many rows `table` holds, on the default connection.
async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

fn has(role: &str) -> (Vec<String>, bool) {
    (vec![role.to_owned()], true)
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
async fn run_as_two_tenants_gives_two_roles_of_one_name_and_central_gives_its_own() {
    for mode in MODES {
        let deployment = Deployment::new("sp_runs", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || grant("admin")).await?;
                run(tenant_id("globex"), || grant("admin")).await?;
                central(|| grant("operator")).await?;

                assert_eq!(run(tenant_id("acme"), seen).await?, has("admin"));
                assert_eq!(run(tenant_id("globex"), seen).await?, has("admin"));
                assert_eq!(central(seen).await?, has("operator"));

                let in_central = central(roles).await?;
                let in_acme = run(tenant_id("acme"), roles).await?;
                if mode == Mode::OneDatabase {
                    let all = [
                        row("", "operator"),
                        row("acme", "admin"),
                        row("globex", "admin"),
                    ];
                    assert_eq!(in_central, all);
                    assert_eq!(in_acme, all);
                } else {
                    assert_eq!(in_central, [row("", "operator")]);
                    assert_eq!(in_acme, [row("acme", "admin")]);
                }
                Ok(())
            })
            .await;
    }
}

/// What a request sees: the roles of the account `1`, or the adapter's error.
async fn roles_of_the_account() -> String {
    let names = async { registrar().await?.user(account(1))?.get_role_names().await };
    match names.await {
        Ok(names) => names.join(","),
        Err(error) => format!("{error}"),
    }
}

/// A request creates the role `writer`, and answers whether it did, or the adapter's error.
async fn create_writer() -> String {
    let created = async { registrar().await?.create_role("writer", "web", None).await };
    match created.await {
        Ok(_) => "created".to_owned(),
        Err(error) => match error.downcast_ref::<Error>() {
            Some(error) => format!("{error:?}"),
            None => format!("{error}"),
        },
    }
}

fn with_routes(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_routing(|routing, _| {
        routing.api(|route| {
            route.get("/roles", roles_of_the_account);
            route.get("/writers", create_writer);
        });
    })
}

#[laravel::test]
async fn a_request_sees_the_roles_of_the_tenant_of_its_domain() {
    for mode in MODES {
        let deployment = Deployment::new("sp_requests", mode);
        let app = deployment.app(with_routes);
        let client = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || grant("admin")).await?;
                central(|| grant("operator")).await?;

                let acme = client.get("http://acme.test/api/roles").await;
                assert_eq!(acme.assert_ok().text(), "admin");
                let globex = client.get("http://globex.test/api/roles").await;
                assert_eq!(globex.assert_ok().text(), "");
                let platform = client.get("http://app.test/api/roles").await;
                assert_eq!(platform.assert_ok().text(), "operator");
                for host in ["acme.test", "app.test"] {
                    let created = client.get(format!("http://{host}/api/writers")).await;
                    assert_eq!(created.assert_ok().text(), "created");
                }

                let mut in_central = central(roles).await?;
                in_central.extend(run(tenant_id("acme"), roles).await?);
                in_central.sort_unstable();
                in_central.dedup();
                assert_eq!(
                    in_central,
                    [
                        row("", "operator"),
                        row("", "writer"),
                        row("acme", "admin"),
                        row("acme", "writer")
                    ]
                );
                Ok(())
            })
            .await;
    }
}

/// What each job saw: the outcome of its create.
static OUTCOMES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// A job that creates the role `writer`, in its tenant when it carries one.
#[derive(Queueable)]
struct CreateWriter {
    label: String,
    tenant_id: Option<TenantId>,
}

#[job]
impl CreateWriter {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        let outcome = create_writer().await;
        OUTCOMES.lock().unwrap().push((self.label, outcome));
        Ok(())
    }
}

fn outcomes_of(label: &str) -> Vec<String> {
    let outcomes = OUTCOMES.lock().unwrap();
    let of_the_label = outcomes.iter().filter(|(of, _)| of == label);
    of_the_label.map(|(_, outcome)| outcome.clone()).collect()
}

#[laravel::test]
async fn a_job_with_in_tenant_creates_in_its_tenant_and_a_job_without_it_is_outside() {
    for mode in MODES {
        let deployment = Deployment::new("sp_jobs", mode);
        let app = deployment.app(|app| app);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let carried = format!("carried {mode:?}");
                let lost = format!("lost {mode:?}");

                let job = CreateWriter {
                    label: carried.clone(),
                    tenant_id: Some(tenant_id("acme")),
                };
                worker.job(job).await.assert_succeeded();
                let job = CreateWriter {
                    label: lost.clone(),
                    tenant_id: None,
                };
                worker.job(job).await.assert_succeeded();

                assert_eq!(outcomes_of(&carried), ["created"]);
                assert_eq!(outcomes_of(&lost), ["Outside"]);
                assert_eq!(
                    run(tenant_id("acme"), roles).await?,
                    [row("acme", "writer")]
                );
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn tenantrys_spawn_keeps_the_tenant_and_the_framework_s_spawn_loses_it() {
    for mode in MODES {
        let deployment = Deployment::new("sp_spawns", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || grant("admin")).await?;

                let (kept, lost) = run(tenant_id("acme"), || async {
                    let kept = redhaven_tenantry::spawn(seen());
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the test shows that this spawn loses the tenant"
                    )]
                    let lost = laravel::task::spawn(async { create_writer().await });
                    Ok::<_, laravel::Error>((kept.await, lost.await))
                })
                .await?;

                assert_eq!(kept??, has("admin"));
                assert_eq!(lost?, "Outside");
                assert_eq!(run(tenant_id("acme"), roles).await?, [row("acme", "admin")]);
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_delete_of_a_tenant_deletes_its_roles_permissions_and_assignments() {
    for mode in MODES {
        let deployment = Deployment::new("sp_deletes", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                for tenant in ["acme", "globex"] {
                    run(tenant_id(tenant), || grant("admin")).await?;
                }
                central(|| grant("operator")).await?;
                let each = mode == Mode::DatabaseForEachTenant;
                assert_eq!(deployment.tenant_has_table("acme", "roles").await?, each);

                tenants::delete(tenant_id("acme")).await?;

                assert!(!deployment.tenant_has_table("acme", "roles").await?);
                assert_eq!(run(tenant_id("globex"), seen).await?, has("admin"));
                assert_eq!(central(seen).await?, has("operator"));
                let left = central(async || {
                    let tables = [
                        "roles",
                        "permissions",
                        "role_has_permissions",
                        "model_has_roles",
                    ];
                    let mut counts = Vec::new();
                    for table in tables {
                        counts.push(count(table).await?);
                    }
                    Ok::<_, laravel::Error>((roles().await?, counts))
                })
                .await?;
                if each {
                    assert_eq!(left, (vec![row("", "operator")], vec![1, 1, 1, 1]));
                } else {
                    let rows = vec![row("", "operator"), row("globex", "admin")];
                    assert_eq!(left, (rows, vec![2, 2, 2, 2]));
                }
                Ok(())
            })
            .await;
    }
}

/// In one database, Tenantry runs work as a tenant that it deleted, and the work writes a role of
/// the deleted tenant. `tests/lifecycle.rs` of the adapter has the fault, and its README says so
/// in its limits. With a database for each tenant, the work runs too, and finds no connection to
/// the tenant's database. This test fails once Tenantry
/// refuses the work: then move the scenario of the model from `fault_in_one_database!` to
/// `scenario!`, and remove the limit.
#[laravel::test]
async fn work_as_a_deleted_tenant_writes_its_rows_in_one_database_alone() {
    for mode in MODES {
        let deployment = Deployment::new("sp_late", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                tenants::delete(tenant_id("acme")).await?;

                let late = run(tenant_id("acme"), async || Ok(create_writer().await)).await;

                let in_central = central(roles).await?;
                if mode == Mode::OneDatabase {
                    assert_eq!(late?, "created");
                    assert_eq!(in_central, [row("acme", "writer")]);
                } else {
                    let late = late?;
                    assert!(
                        late.contains("tenant_acme"),
                        "the work finds no database: {late}"
                    );
                    assert_eq!(in_central, []);
                }
                Ok(())
            })
            .await;
    }
}

/// With a database for each tenant, a key names a row of each tenant's database. The oracle found
/// that a role that one tenant read reached the role of the same key in another: a role's
/// `grant_key` is a key that no row has in the work of another tenant.
#[laravel::test]
async fn a_role_that_one_tenant_read_reaches_no_role_of_another() {
    for mode in MODES {
        let deployment = Deployment::new("sp_models", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("globex"), || grant("admin")).await?;
                let acme = run(tenant_id("acme"), async || {
                    registrar().await?.create_role("admin", "web", None).await
                })
                .await?;

                let (reloaded, deleted) = run(tenant_id("globex"), async || {
                    let registrar = registrar().await?;
                    let reloaded = registrar.role(&acme).await.err();
                    let deleted = registrar.delete_role(&acme).await;
                    Ok::<_, laravel::Error>((reloaded, deleted))
                })
                .await?;

                assert!(reloaded.is_some(), "globex reloads the role of acme");
                deleted?;
                assert_eq!(run(tenant_id("globex"), seen).await?, has("admin"));
                let in_acme = run(tenant_id("acme"), roles).await?;
                assert!(in_acme.contains(&row("acme", "admin")));
                Ok(())
            })
            .await;
    }
}
