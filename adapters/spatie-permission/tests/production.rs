//! Tests of what only a deployment shows: writers on connections of their own, whose transactions
//! commit. An application in a test has one connection and never commits. So each test here has an
//! application in the `production` environment, on a database of its own.

mod common;

use common::deployment::{Deployment, snapshot_isolation, together};
use common::{account, count, registrar, row, rows, tenant};
use laravel::db::ErrorKind;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_permission::TenantRole;

/// Creates the role `name` in `scope`, on a connection of the pool.
async fn create_role_in(scope: Current, name: &'static str) -> laravel::Result<()> {
    redhaven_tenant_contract::enter(scope, async move {
        registrar::<TenantRole>()
            .await?
            .create_role(name, "web", None)
            .await
            .map(drop)
    })
    .await
}

/// Whether `error` is the database's refusal of a second row of one key: a unique violation, or,
/// on MariaDB with snapshot isolation, a row that changed after the writer's snapshot.
async fn is_duplicate(error: &laravel::Error) -> laravel::Result<bool> {
    let Some(server) = error
        .downcast_ref::<laravel::db::DatabaseError>()
        .and_then(laravel::db::DatabaseError::as_server_error)
    else {
        return Ok(false);
    };
    let changed = snapshot_isolation().await? && server.mysql_errno == Some(1020);

    Ok(server.kind == ErrorKind::UniqueViolation || changed)
}

#[laravel::test]
async fn many_writers_of_one_role_in_one_tenant_create_it_once() {
    let deployment = Deployment::new("one_tenant");
    deployment
        .run(deployment.configure().create(), async || {
            let work = (0..12).map(|_| create_role_in(tenant("acme"), "admin"));
            let done = together(work).await;

            assert_eq!(done.iter().filter(|done| done.is_ok()).count(), 1);
            for error in done.iter().filter_map(|done| done.as_ref().err()) {
                assert!(is_duplicate(error).await?, "{error}");
            }
            assert_eq!(rows("roles").await?, [row("acme", "admin")]);
            Ok(())
        })
        .await;
}

#[laravel::test]
async fn writers_of_one_role_in_many_tenants_each_create_it() {
    let deployment = Deployment::new("many_tenants");
    deployment
        .run(deployment.configure().create(), async || {
            let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
            let work = ids.map(|id| create_role_in(tenant(id), "admin"));
            let work = work
                .into_iter()
                .chain([create_role_in(Current::Central, "admin")]);
            let done = together(work).await;

            for done in done {
                done?;
            }
            let mut expected = vec![row("", "admin")];
            expected.extend(ids.map(|id| row(id, "admin")));
            assert_eq!(rows("roles").await?, expected);
            Ok(())
        })
        .await;
}

#[laravel::test]
async fn a_committed_assignment_of_a_tenant_is_never_seen_on_the_connections_of_another() {
    let deployment = Deployment::new("committed");
    deployment
        .run(deployment.configure().create(), async || {
            let given = redhaven_tenant_contract::enter(tenant("acme"), async {
                let registrar = registrar::<TenantRole>().await?;
                registrar.create_permission("edit articles", "web").await?;
                registrar.create_role("admin", "web", None).await?;
                let user = registrar.user(account(1))?;
                user.assign_role("admin").await?;
                user.give_permission_to("edit articles").await
            });
            given.await?;

            let work = ["acme", "globex", "acme", "globex"].map(|id| {
                redhaven_tenant_contract::enter(tenant(id), async {
                    let registrar = registrar::<TenantRole>().await?;
                    let user = registrar.user(account(1))?;
                    Ok::<_, laravel::Error>((
                        user.get_role_names().await?,
                        user.can("edit articles").await?,
                    ))
                })
            });
            let seen: Vec<_> = together(work).await.into_iter().collect::<Result<_, _>>()?;

            let acme = (vec!["admin".to_owned()], true);
            let globex = (Vec::new(), false);
            assert_eq!(seen, [acme.clone(), globex.clone(), acme, globex]);
            assert_eq!(count("model_has_roles").await?, 1);
            assert_eq!(count("model_has_permissions").await?, 1);
            Ok(())
        })
        .await;
}
