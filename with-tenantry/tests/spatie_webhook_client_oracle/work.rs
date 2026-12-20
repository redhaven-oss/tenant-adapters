//! The steps of the oracle: work of one scope through Spatie's processor and the adapter's model,
//! and Tenantry's delete of a tenant.

use std::fmt;
use std::sync::Arc;

use laravel::axum::body::Body;
use laravel::db;
use laravel::http::Request;
use laravel::queue::{IntoMiddleware, Queueable, job};
use redhaven_tenant_spatie_webhook_client::{Error, TenantWebhookCall, TenantWebhookCallModel};
use redhaven_tenantry::{TenantId, central, in_tenant, run, tenants};
use serde_json::json;
use spatie_laravel_webhook_client::{
    QueuedJob, SignatureValidator, WebhookCall, WebhookCallLookup, WebhookCallModel, WebhookConfig,
    WebhookProcessor,
};

use super::facts::rows_here;
use super::known::Finding;
use super::model::{EVENTS, SCOPES, TENANTS};
use super::rng::Rng;
use crate::common::tenant_id;

/// A step, in the scope `scope`: `""` is central.
#[derive(Clone, Debug)]
pub enum Op {
    /// Receives the webhook of the event.
    Receive(&'static str),
    /// Receives the webhook of the event, and makes its call 60 days old.
    ReceiveOld(&'static str),
    /// Whether the lookup of a profile finds a call of the event.
    Exists(&'static str),
    /// The calls that the adapter's `find` finds, by each ID of the connection.
    Find,
    /// The calls that Spatie's own `find` finds, by each ID of the connection.
    SpatieFind,
    /// Saves an error on each call of the connection: as the call of its own tenant, and as a call
    /// of the scope.
    SaveError,
    /// The adapter's prune of the calls older than 30 days.
    Prune,
    /// Spatie's own prune of the calls older than 30 days.
    SpatiePrune,
    /// Tenantry's `tenants::delete`, then a create of the same ID.
    DeleteTenant,
}

/// What a step returned: nothing, or what a read saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Nothing,
    Names(Vec<String>),
}

pub struct Step {
    pub scope: &'static str,
    pub op: Op,
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = if self.scope.is_empty() {
            "central"
        } else {
            self.scope
        };
        write!(formatter, "{:?} in {scope}", self.op)
    }
}

/// A random step.
pub fn generate(rng: &mut Rng) -> Step {
    let scope = *rng.pick(&SCOPES);
    let event = *rng.pick(&EVENTS);
    let weights = [20, 8, 10, 10, 5, 6, 6, 5, 2];
    let mut op = match rng.weighted(&weights) {
        0 => Op::Receive(event),
        1 => Op::ReceiveOld(event),
        2 => Op::Exists(event),
        3 => Op::Find,
        4 => Op::SpatieFind,
        5 => Op::SaveError,
        6 => Op::Prune,
        7 => Op::SpatiePrune,
        _ => Op::DeleteTenant,
    };
    let scope = match op {
        Op::DeleteTenant if scope.is_empty() => *rng.pick(&TENANTS),
        _ => scope,
    };
    if matches!(op, Op::SpatieFind) && Finding::SpatieFind.is_open() {
        op = Op::Find;
    }
    if matches!(op, Op::SpatiePrune) && Finding::SpatiePrune.is_open() {
        op = Op::Prune;
    }

    Step { scope, op }
}

/// Runs `work` in `scope`, as Tenantry runs it.
async fn within<T>(
    scope: &'static str,
    work: impl Future<Output = laravel::Result<T>>,
) -> laravel::Result<T> {
    let work = Box::pin(work);
    if scope.is_empty() {
        Box::pin(central(|| work)).await
    } else {
        Box::pin(run(tenant_id(scope), || work)).await
    }
}

impl Step {
    pub async fn execute(&self) -> laravel::Result<Seen> {
        let scope = self.scope;
        if let Op::DeleteTenant = self.op {
            tenants::delete(tenant_id(scope)).await?;
            let domain = format!("{scope}.test");
            tenants::create()
                .id(tenant_id(scope))
                .domain(&domain)
                .await?;
            return Ok(Seen::Nothing);
        }
        within(scope, act(self.op.clone())).await
    }
}

/// A validator that accepts each request.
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

/// The job of a call, as the crate's README writes it: it carries the call's ID and its tenant,
/// and finds the call again in its tenant. The queue `sync` runs it at once.
#[derive(Queueable)]
struct Handle {
    call_id: i64,
    tenant_id: Option<TenantId>,
}

#[job]
impl Handle {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        TenantWebhookCall::find(self.call_id)
            .await?
            .ok_or_else(|| laravel::Error::msg("the job finds no call"))?;
        Ok(())
    }
}

/// Receives the webhook `event` through Spatie's processor and the adapter's model, and returns
/// the ID of its call.
async fn receive(event: &str) -> laravel::Result<i64> {
    let mut config = WebhookConfig::new("stripe", "secret");
    config.signature_validator = Arc::new(Trust);
    let mut request = Request::from_http(
        laravel::axum::http::Request::builder()
            .method("POST")
            .uri("https://app.test/api/webhooks/stripe")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "event": event }).to_string()))
            .map_err(|error| laravel::Error::msg(error.to_string()))?,
    );
    request.load_input().await?;
    let job = QueuedJob::new(|call: TenantWebhookCall| Handle {
        call_id: call.call.id,
        tenant_id: call.tenant_id.parse().ok(),
    });
    let processor = WebhookProcessor::new(config, TenantWebhookCallModel, job);
    let mut call = processor
        .model
        .store_webhook(&processor.config, &request, &[])
        .await?;
    processor.dispatch(&mut call).await?;
    Ok(call.call.id)
}

/// The events of `calls`, as the oracle names them.
fn seen<'a>(calls: impl IntoIterator<Item = &'a WebhookCall>) -> Seen {
    let mut seen: Vec<_> = calls
        .into_iter()
        .map(|call| {
            let event = call.payload["event"].as_str().unwrap_or_default();
            super::model::named(event, call.exception.is_some())
        })
        .collect();
    seen.sort_unstable();
    Seen::Names(seen)
}

/// Does `op` in the scope that the work is in.
async fn act(op: Op) -> laravel::Result<Seen> {
    match op {
        Op::Receive(event) => {
            receive(event).await?;
        }
        Op::ReceiveOld(event) => {
            let id = receive(&format!("{event} (old)")).await?;
            db::table("webhook_calls")
                .filter(db::col("id").eq(id))
                .update(db::values! { created_at: "2000-01-01 00:00:00.000000" })
                .await?;
        }
        Op::Exists(event) => {
            let exists = TenantWebhookCallModel
                .exists("stripe", "event", event)
                .await?;
            return Ok(Seen::Names(vec![format!("{exists}")]));
        }
        Op::Find => {
            let mut found = Vec::new();
            for row in rows_here().await? {
                if let Some(call) = TenantWebhookCall::find(row.id).await? {
                    found.push(call.call);
                }
            }
            return Ok(seen(&found));
        }
        Op::SpatieFind => {
            let mut found = Vec::new();
            for row in rows_here().await? {
                if let Some(call) = WebhookCall::find(row.id).await? {
                    found.push(call);
                }
            }
            return Ok(seen(&found));
        }
        Op::SaveError => return save_errors().await,
        Op::Prune => {
            let pruned = TenantWebhookCall::prune(Some(30)).await?;
            return Ok(Seen::Names(vec![format!("pruned {pruned}")]));
        }
        Op::SpatiePrune => {
            let pruned = WebhookCall::prune(Some(30)).await?;
            return Ok(Seen::Names(vec![format!("pruned {pruned}")]));
        }
        Op::DeleteTenant => unreachable!("`Step::execute` does {op:?} itself"),
    }
    Ok(Seen::Nothing)
}

/// Saves an error on each call of the connection, as the call of the tenant of its row, and as a
/// call of the work's tenant. The save of a call of another tenant fails with `OtherTenant`, and
/// the save of a call that names the work's tenant changes no row of another. It returns how many
/// saves succeeded as the call of the tenant of its row.
async fn save_errors() -> laravel::Result<Seen> {
    let here: String = redhaven_tenantry::id().unwrap_or_default();
    let mut saved = 0;
    for row in rows_here().await? {
        let Some(call) = db::table("webhook_calls")
            .filter(db::col("id").eq(row.id))
            .first::<WebhookCall>()
            .await?
        else {
            continue;
        };
        let error = Some(json!({ "message": "failed" }));
        let mut own = TenantWebhookCall {
            tenant_id: row.tenant_id.clone(),
            call: call.clone(),
        };
        match TenantWebhookCallModel
            .save_exception(&mut own, error.clone())
            .await
        {
            Ok(()) if row.tenant_id == here => saved += 1,
            Ok(()) => {
                return Err(laravel::Error::msg(format!(
                    "the save of a call of {:?} succeeded",
                    row.tenant_id
                )));
            }
            Err(spatie_laravel_webhook_client::Error::Framework(error))
                if row.tenant_id != here
                    && matches!(error.downcast_ref::<Error>(), Some(Error::OtherTenant)) => {}
            Err(error) => return Err(error.into()),
        }
        let mut named_here = TenantWebhookCall {
            tenant_id: here.clone(),
            call,
        };
        TenantWebhookCallModel
            .save_exception(&mut named_here, error)
            .await?;
    }
    Ok(Seen::Names(vec![format!("saved {saved}")]))
}
