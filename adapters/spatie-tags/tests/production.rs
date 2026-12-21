//! Tests of what only a deployment shows: writers on connections of their own, whose transactions
//! commit. An application in a test has one connection and never commits. So each test here has an
//! application in the `production` environment, on a database of its own.

mod common;

use common::deployment::{Deployment, together};
use common::{assignment, assignments, names, post, post_s, row, rows, tag, tags, tenant};
use laravel::db;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_tags::TenantTag;
use spatie_tags::Tags;

/// Finds or creates the tag `name` in `scope`, on a connection of the pool.
async fn tag_in(scope: Current, name: String) -> laravel::Result<TenantTag> {
    redhaven_tenant_contract::enter(scope, async move { tag(&name).await }).await
}

/// The names of the tags of the tenant `id`, in their order.
async fn names_in(id: &str) -> laravel::Result<Vec<String>> {
    let tags = redhaven_tenant_contract::enter(tenant(id), async {
        Tags::<TenantTag>::ordered().get().await
    })
    .await?;
    Ok(names(&tags))
}

#[laravel::test]
async fn many_writers_in_one_tenant_each_create_a_tag_of_the_tenant() {
    let deployment = Deployment::new("one_tenant");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = (0..8).map(|n| tag_in(tenant("acme"), format!("{n}")));
        for done in Box::pin(together(work)).await {
            done?;
        }

        let expected: Vec<_> = (0..8).map(|n| row("acme", &format!("{n}"))).collect();
        assert_eq!(rows().await?, expected);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn writers_in_many_tenants_each_create_a_tag_of_their_own() {
    let deployment = Deployment::new("many_tenants");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let work = ids.map(|id| tag_in(tenant(id), "rust".to_owned()));
        let work = work
            .into_iter()
            .chain([tag_in(Current::Central, "rust".to_owned())]);
        for done in Box::pin(together(work)).await {
            done?;
        }

        let mut expected = vec![row("", "rust")];
        expected.extend(ids.map(|id| row(id, "rust")));
        assert_eq!(rows().await?, expected);
        for id in ids {
            assert_eq!(names_in(id).await?, ["rust"]);
        }
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn a_committed_tag_of_a_tenant_is_never_seen_on_the_connections_of_another() {
    let deployment = Deployment::new("committed");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        tag_in(tenant("acme"), "acme".to_owned()).await?;

        let work = ["acme", "globex", "acme", "globex"].map(names_in);
        let seen: Vec<_> = Box::pin(together(work))
            .await
            .into_iter()
            .collect::<Result<_, _>>()?;

        let acme = vec!["acme".to_owned()];
        assert_eq!(seen, [acme.clone(), Vec::new(), acme, Vec::new()]);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn writers_in_two_tenants_tag_one_post_at_once_and_each_keeps_its_own() {
    let deployment = Deployment::new("assignments");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let one = post("one").await?.id;
        let work = ["acme", "globex", "acme", "globex"]
            .into_iter()
            .enumerate()
            .map(|(n, id)| {
                redhaven_tenant_contract::enter(tenant(id), async move {
                    let tags = tags();
                    let name = format!("{id} {n}");
                    post_s(one).attach_names(&tags, &[&name], None).await?;
                    Ok::<_, laravel::Error>(())
                })
            });
        for done in Box::pin(together(work)).await {
            done?;
        }
        let synced = redhaven_tenant_contract::enter(tenant("acme"), async move {
            let tags = tags();
            post_s(one).sync_names(&tags, &["acme 0"], None).await
        })
        .await?;

        assert_eq!(names(&synced), ["acme 0"]);
        assert_eq!(
            assignments().await?,
            [
                assignment("acme", "acme 0", one),
                assignment("globex", "globex 1", one),
                assignment("globex", "globex 3", one),
            ]
        );
        assert_eq!(db::table("tags").count().await?, 4);
        Ok(())
    }))
    .await;
}
