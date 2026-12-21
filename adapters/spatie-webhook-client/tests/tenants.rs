//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant_contract::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use redhaven_tenant_contract::{Current, Tenancy};
use redhaven_tenant_spatie_webhook_client::{Error, TenantWebhookCall, TenantWebhookCallModel};
use serde_json::json;
use spatie_laravel_webhook_client::{
    DatabaseWebhookCallModel, WebhookCall, WebhookCallLookup, WebhookCallModel,
};

redhaven_tenant_contract::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Receives the webhook `event`, with the work in `scope`.
async fn receive_in(
    scope: Current,
    event: &str,
) -> Result<TenantWebhookCall, spatie_laravel_webhook_client::Error> {
    redhaven_tenant_contract::enter(scope, receive(event)).await
}

/// The events of the calls that `find` finds by the IDs of `calls`, with the work in `scope`.
async fn found_in(scope: Current, calls: &[&TenantWebhookCall]) -> laravel::Result<Vec<String>> {
    redhaven_tenant_contract::enter(scope, async {
        let mut found = Vec::new();
        for call in calls {
            if let Some(call) = TenantWebhookCall::find(call.call.id).await? {
                found.push(event(&call.call).to_owned());
            }
        }
        Ok(found)
    })
    .await
}

/// Whether a call of the endpoint `stripe` has the payload's `event`, with the work in `scope`.
async fn exists_in(scope: Current, event: &str) -> laravel::Result<bool> {
    let exists = redhaven_tenant_contract::enter(
        scope,
        TenantWebhookCallModel.exists("stripe", "event", event),
    )
    .await?;
    Ok(exists)
}

/// Makes each call older than a year.
async fn age_each_call() -> laravel::Result<()> {
    db::table("webhook_calls")
        .update(db::values! { created_at: "2000-01-01 00:00:00.000000" })
        .await?;
    Ok(())
}

/// Deletes the rows of the tenant `id` from each tenant table, as a tenancy package does on
/// `tenants::delete`.
async fn delete_tenant(id: &str) -> laravel::Result<()> {
    for table in redhaven_tenant_contract::tenant_tables() {
        db::table(table.table())
            .filter(db::col(table.column()).eq(id))
            .delete()
            .await?;
    }
    Ok(())
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn the_tenancy_package_finds_the_webhook_calls_and_their_tenant_column() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert_eq!(tables, [("webhook_calls", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn two_tenants_and_central_each_have_their_own_calls() -> laravel::Result<()> {
    let acme = receive_in(tenant("acme"), "acme paid").await?;
    let globex = receive_in(tenant("globex"), "globex paid").await?;
    let central = receive_in(Current::Central, "central paid").await?;

    assert_eq!(
        [&*acme.tenant_id, &*globex.tenant_id, &*central.tenant_id],
        ["acme", "globex", ""]
    );
    assert_eq!(
        rows().await?,
        [
            row("", "central paid"),
            row("acme", "acme paid"),
            row("globex", "globex paid"),
        ]
    );
    let each = [&acme, &globex, &central];
    assert_eq!(
        found_in(tenant("acme"), &each).await?,
        texts(&["acme paid"])
    );
    assert_eq!(
        found_in(tenant("globex"), &each).await?,
        texts(&["globex paid"])
    );
    assert_eq!(
        found_in(Current::Central, &each).await?,
        texts(&["central paid"])
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_call_of_the_job_is_the_stored_call_of_its_tenant() -> laravel::Result<()> {
    let call = receive_in(tenant("acme"), "acme paid").await?;
    let found =
        redhaven_tenant_contract::enter(tenant("acme"), TenantWebhookCall::find(call.call.id))
            .await?
            .expect("the call");

    assert_eq!(found.tenant_id, "acme");
    assert_eq!(event(&found.call), "acme paid");
    assert_eq!(
        found.call.payload,
        json!({ "event": "acme paid", "id": "acme paid" })
    );
    assert_eq!(found.call.exception, None);
    assert_eq!(found.call.updated_at, call.call.updated_at);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_find_finds_the_call_of_any_tenant() -> laravel::Result<()> {
    let call = receive_in(tenant("acme"), "acme paid").await?;

    let found =
        redhaven_tenant_contract::enter(tenant("globex"), WebhookCall::find(call.call.id)).await?;

    assert_eq!(found.map(|found| found.id), Some(call.call.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_lookup_of_a_profile_reads_the_calls_of_the_tenant_alone() -> laravel::Result<()> {
    receive_in(tenant("acme"), "acme paid").await?;
    receive_in(Current::Central, "central paid").await?;

    assert!(exists_in(tenant("acme"), "acme paid").await?);
    assert!(!exists_in(tenant("globex"), "acme paid").await?);
    assert!(!exists_in(Current::Central, "acme paid").await?);
    assert!(exists_in(Current::Central, "central paid").await?);
    assert!(!exists_in(tenant("acme"), "central paid").await?);
    assert!(!exists_in(tenant("acme"), "globex paid").await?);
    let other_endpoint = redhaven_tenant_contract::enter(
        tenant("acme"),
        TenantWebhookCallModel.exists("github", "event", "acme paid"),
    )
    .await?;
    assert!(!other_endpoint);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_failed_job_saves_its_error_on_the_call_of_its_tenant() -> laravel::Result<()> {
    let failed = redhaven_tenant_contract::enter(tenant("acme"), receive_failing("acme paid"))
        .await
        .unwrap_err();

    assert!(failed.to_string().contains("the queue is down"), "{failed}");
    let rows = all().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].tenant_id, "acme");
    let message = &rows[0].exception.as_ref().expect("an error")["message"];
    assert_eq!(message, "the queue is down");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_dispatch_again_clears_the_error_of_the_call() -> laravel::Result<()> {
    let mut call = receive_in(tenant("acme"), "acme paid").await?;
    let error = json!({ "message": "earlier" });
    redhaven_tenant_contract::enter(
        tenant("acme"),
        TenantWebhookCallModel.save_exception(&mut call, Some(error.clone())),
    )
    .await?;
    assert_eq!(call.call.exception, Some(error.clone()));
    assert_eq!(all().await?[0].exception, Some(error));

    redhaven_tenant_contract::enter(
        tenant("acme"),
        TenantWebhookCallModel.save_exception(&mut call, None),
    )
    .await?;

    assert_eq!(call.call.exception, None);
    assert_eq!(all().await?[0].exception, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_save_of_an_error_on_the_call_of_another_tenant_is_refused() -> laravel::Result<()> {
    let mut call = receive_in(tenant("acme"), "acme paid").await?;
    let before = call.call.updated_at.clone();

    for scope in [tenant("globex"), Current::Central] {
        let error = redhaven_tenant_contract::enter(
            scope,
            TenantWebhookCallModel.save_exception(&mut call, Some(json!({ "message": "across" }))),
        )
        .await
        .unwrap_err();
        assert!(matches!(adapter_in(&error), Error::OtherTenant), "{error}");
    }

    assert_eq!(call.call.exception, None);
    assert_eq!(call.call.updated_at, before);
    assert_eq!(all().await?[0].exception, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_call_that_names_another_tenant_saves_no_error_on_its_row() -> laravel::Result<()> {
    let call = receive_in(tenant("acme"), "acme paid").await?;
    let mut forged = TenantWebhookCall {
        tenant_id: "globex".into(),
        call: call.call,
    };

    redhaven_tenant_contract::enter(
        tenant("globex"),
        TenantWebhookCallModel.save_exception(&mut forged, Some(json!({ "message": "across" }))),
    )
    .await?;

    assert_eq!(all().await?[0].exception, None);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_prune_deletes_the_old_calls_of_the_tenant_alone() -> laravel::Result<()> {
    for scope in [tenant("acme"), tenant("globex"), Current::Central] {
        receive_in(scope, "old").await?;
    }
    age_each_call().await?;
    for scope in [tenant("acme"), tenant("globex"), Current::Central] {
        receive_in(scope, "new").await?;
    }

    let none =
        redhaven_tenant_contract::enter(tenant("acme"), TenantWebhookCall::prune(None)).await?;
    let acme =
        redhaven_tenant_contract::enter(tenant("acme"), TenantWebhookCall::prune(Some(30))).await?;
    let central =
        redhaven_tenant_contract::enter(Current::Central, TenantWebhookCall::prune(Some(30)))
            .await?;

    assert_eq!((none, acme, central), (0, 1, 1));
    assert_eq!(
        rows().await?,
        [
            row("", "new"),
            row("acme", "new"),
            row("globex", "new"),
            row("globex", "old"),
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_prune_keeps_the_calls_younger_than_its_days() -> laravel::Result<()> {
    receive_in(tenant("acme"), "new").await?;
    db::table("webhook_calls")
        .update(db::values! {
            created_at: laravel::now()
                .timestamp()
                .checked_sub(laravel::time::SignedDuration::from_hours(24 * 29))
                .unwrap()
                .strftime("%Y-%m-%d %H:%M:%S%.6f")
                .to_string(),
        })
        .await?;

    let kept =
        redhaven_tenant_contract::enter(tenant("acme"), TenantWebhookCall::prune(Some(30))).await?;
    let pruned =
        redhaven_tenant_contract::enter(tenant("acme"), TenantWebhookCall::prune(Some(28))).await?;

    assert_eq!((kept, pruned), (0, 1));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_prune_deletes_the_old_calls_of_each_tenant() -> laravel::Result<()> {
    receive_in(tenant("acme"), "acme").await?;
    receive_in(tenant("globex"), "globex").await?;
    age_each_call().await?;

    let pruned =
        redhaven_tenant_contract::enter(tenant("acme"), WebhookCall::prune(Some(30))).await?;

    assert_eq!(pruned, 2);
    assert_eq!(rows().await?, []);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_model_stores_calls_of_no_tenant() -> laravel::Result<()> {
    let call = redhaven_tenant_contract::enter(
        tenant("acme"),
        receive_with(DatabaseWebhookCallModel, "acme"),
    )
    .await?;

    assert_eq!(event(&call), "acme");
    assert_eq!(rows().await?, [row("", "acme")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn with_a_tenancy_package_work_outside_every_scope_is_refused() -> laravel::Result<()> {
    let call = receive_in(tenant("acme"), "acme paid").await?;

    let received = receive("outside").await.unwrap_err();
    let exists = TenantWebhookCallModel
        .exists("stripe", "event", "acme paid")
        .await
        .unwrap_err();
    let saved = TenantWebhookCallModel
        .save_exception(&mut call.clone(), None)
        .await
        .unwrap_err();
    for error in [&received, &exists, &saved] {
        assert!(is_outside(error), "{error}");
    }
    let found = TenantWebhookCall::find(call.call.id).await.unwrap_err();
    let pruned = TenantWebhookCall::prune(None).await.unwrap_err();
    for error in [&found, &pruned] {
        assert!(matches!(adapter(error), Error::Outside), "{error}");
    }
    assert_eq!(rows().await?, [row("acme", "acme paid")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_has_1_to_63_characters() -> laravel::Result<()> {
    let longest = "a".repeat(63);
    receive_in(tenant(&longest), "longest").await?;

    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = receive_in(tenant(&id), "invalid").await.unwrap_err();
        assert!(
            matches!(adapter_in(&error), Error::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
        let error = redhaven_tenant_contract::enter(tenant(&id), TenantWebhookCall::find(1))
            .await
            .unwrap_err();
        assert!(
            matches!(adapter(&error), Error::InvalidTenant { .. }),
            "{error}"
        );
    }
    assert_eq!(rows().await?, [row(&longest, "longest")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_tenant_s_rows_removes_its_calls_and_keeps_the_others() -> laravel::Result<()> {
    receive_in(Current::Central, "central").await?;
    let acme = receive_in(tenant("acme"), "acme").await?;
    receive_in(tenant("globex"), "globex").await?;

    delete_tenant("acme").await?;

    assert_eq!(rows().await?, [row("", "central"), row("globex", "globex")]);
    assert_eq!(found_in(tenant("acme"), &[&acme]).await?, texts(&[]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn two_tenants_whose_ids_differ_in_case_have_their_own_calls() -> laravel::Result<()> {
    let lower = receive_in(tenant("acme"), "lower").await?;
    let upper = receive_in(tenant("Acme"), "upper").await?;
    let both = [&lower, &upper];

    assert_eq!(found_in(tenant("acme"), &both).await?, texts(&["lower"]));
    assert_eq!(found_in(tenant("Acme"), &both).await?, texts(&["upper"]));
    assert!(!exists_in(tenant("Acme"), "lower").await?);
    Ok(())
}
