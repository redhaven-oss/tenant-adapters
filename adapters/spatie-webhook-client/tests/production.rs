//! Tests of what only a deployment shows: writers on connections of their own, whose transactions
//! commit. An application in a test has one connection and never commits. So each test here has an
//! application in the `production` environment, on a database of its own.

mod common;

use common::deployment::{Deployment, together};
use common::{count, event, receive, row, rows, tenant};
use laravel::db;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_webhook_client::TenantWebhookCall;

/// Receives the webhook `event` in `scope`, on a connection of the pool.
async fn receive_in(
    scope: Current,
    event: String,
) -> Result<TenantWebhookCall, spatie_laravel_webhook_client::Error> {
    redhaven_tenant_contract::enter(scope, async move { receive(&event).await }).await
}

/// The event of the call `id`, as `find` reads it in `scope`.
async fn found_in(scope: Current, id: i64) -> laravel::Result<Option<String>> {
    let found = redhaven_tenant_contract::enter(scope, TenantWebhookCall::find(id)).await?;
    Ok(found.map(|found| event(&found.call).to_owned()))
}

#[laravel::test]
async fn many_writers_in_one_tenant_each_store_a_call_of_the_tenant() {
    let deployment = Deployment::new("one_tenant");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = (0..8).map(|n| receive_in(tenant("acme"), format!("{n}")));
        for done in Box::pin(together(work)).await {
            assert_eq!(done?.tenant_id, "acme");
        }

        let expected: Vec<_> = (0..8).map(|n| row("acme", &format!("{n}"))).collect();
        assert_eq!(rows().await?, expected);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn writers_in_many_tenants_each_store_a_call_of_their_own() {
    let deployment = Deployment::new("many_tenants");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let work = ids.map(|id| receive_in(tenant(id), id.to_owned()));
        let work = work
            .into_iter()
            .chain([receive_in(Current::Central, "central".to_owned())]);
        let mut calls = Vec::new();
        for done in Box::pin(together(work)).await {
            calls.push(done?);
        }

        let mut expected = vec![row("", "central")];
        expected.extend(ids.map(|id| row(id, id)));
        assert_eq!(rows().await?, expected);
        let mut tenants: Vec<_> = calls.iter().map(|call| call.tenant_id.as_str()).collect();
        tenants.sort_unstable();
        assert_eq!(tenants, ["", "a", "b", "c", "d", "e", "f", "g", "h"]);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn a_committed_call_of_a_tenant_is_never_seen_on_the_connections_of_another() {
    let deployment = Deployment::new("committed");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let id = receive_in(tenant("acme"), "acme".to_owned()).await?.call.id;

        let work = ["acme", "globex", "acme", "globex"].map(|scope| found_in(tenant(scope), id));
        let seen: Vec<_> = Box::pin(together(work))
            .await
            .into_iter()
            .collect::<Result<_, _>>()?;

        let acme = Some("acme".to_owned());
        assert_eq!(seen, [acme.clone(), None, acme, None]);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn a_call_stored_in_a_transaction_commits_and_rolls_back_with_it() {
    let deployment = Deployment::new("transactions");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = ["acme", "globex", "acme", "globex"]
            .into_iter()
            .enumerate()
            .map(|(n, id)| {
                redhaven_tenant_contract::enter(tenant(id), async move {
                    db::default_connection()?
                        .transaction(async |_| {
                            receive(id).await?;
                            if n >= 2 {
                                return Err(laravel::Error::msg("the work rolls back"));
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
            [row("acme", "acme"), row("globex", "globex")]
        );
        assert_eq!(count("webhook_calls").await?, 2);
        Ok(())
    }))
    .await;
}
