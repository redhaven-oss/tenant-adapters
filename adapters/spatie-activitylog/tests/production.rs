//! Tests of what only a deployment shows: writers on connections of their own, whose transactions
//! commit. An application in a test has one connection and never commits. So each test here has an
//! application in the `production` environment, on a database of its own.

mod common;

use common::deployment::{Deployment, together};
use common::{Article, count, descriptions, log, row, rows, tenant};
use laravel::db;
use laravel::model::create;
use redhaven_tenant_contract::Current;

/// Logs the activity `description` on the article `1` in `scope`, on a connection of the pool.
async fn log_in(scope: Current, description: String) -> spatie_activitylog::Result<Option<i64>> {
    redhaven_tenant_contract::enter(scope, async move { log(1, &description).await }).await
}

#[laravel::test]
async fn many_writers_in_one_tenant_each_log_an_activity_of_the_tenant() {
    let deployment = Deployment::new("one_tenant");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = (0..8).map(|n| log_in(tenant("acme"), format!("{n}")));
        for done in Box::pin(together(work)).await {
            assert!(done?.is_some());
        }

        let expected: Vec<_> = (0..8).map(|n| row("acme", &format!("{n}"))).collect();
        assert_eq!(rows().await?, expected);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn writers_in_many_tenants_each_log_an_activity_of_their_own() {
    let deployment = Deployment::new("many_tenants");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let work = ids.map(|id| log_in(tenant(id), id.to_owned()));
        let work = work
            .into_iter()
            .chain([log_in(Current::Central, "central".to_owned())]);
        for done in Box::pin(together(work)).await {
            done?;
        }

        let mut expected = vec![row("", "central")];
        expected.extend(ids.map(|id| row(id, id)));
        assert_eq!(rows().await?, expected);
        for id in ids {
            let seen = redhaven_tenant_contract::enter(tenant(id), descriptions()).await?;
            assert_eq!(seen, [id]);
        }
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn a_committed_activity_of_a_tenant_is_never_seen_on_the_connections_of_another() {
    let deployment = Deployment::new("committed");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        log_in(tenant("acme"), "acme".to_owned()).await?;

        let work = ["acme", "globex", "acme", "globex"]
            .map(|scope| redhaven_tenant_contract::enter(tenant(scope), descriptions()));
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
async fn the_activity_of_a_model_s_write_commits_and_rolls_back_with_the_write() {
    let deployment = Deployment::new("transactions");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = ["acme", "globex", "acme", "globex"]
            .into_iter()
            .enumerate()
            .map(|(n, id)| {
                redhaven_tenant_contract::enter(tenant(id), async move {
                    db::default_connection()?
                        .transaction(async |_| {
                            create!(Article { title: id }).await?;
                            if n >= 2 {
                                return Err(laravel::Error::msg("the write rolls back"));
                            }
                            Ok(())
                        })
                        .await
                })
            });
        let done = Box::pin(together(work)).await;

        assert_eq!(
            done.iter().map(Result::is_ok).collect::<Vec<_>>(),
            [true, true, false, false]
        );
        assert_eq!(
            rows().await?,
            [row("acme", "created"), row("globex", "created")]
        );
        assert_eq!(count("articles").await?, 2);
        Ok(())
    }))
    .await;
}
