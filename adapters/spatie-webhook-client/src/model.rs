use std::pin::Pin;

use async_trait::async_trait;
use laravel::db;
use laravel::http::Request;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spatie_laravel_webhook_client::{
    Attachment, DatabaseWebhookCallModel, Error as WebhookError, WebhookCall, WebhookCallLookup,
    WebhookCallModel, WebhookConfig,
};

use crate::error::Error;
use crate::tenant::{CALLS, COLUMN, Tenant};

/// The webhook calls of the work's tenant, in the table `webhook_calls`: Spatie's
/// `WebhookCallModel`, in the place of its `DatabaseWebhookCallModel`.
///
/// Give it to Spatie's processor, as in
/// `WebhookProcessor::new(config, TenantWebhookCallModel, job)`. Each store writes the work's
/// tenant. Each lookup of a profile, and each save of a call's error, reads and writes the calls
/// of the work's tenant alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct TenantWebhookCallModel;

/// A webhook call of one tenant: Spatie's `WebhookCall`, and the ID of its tenant.
///
/// It is the call that Spatie's processor gives the job's factory. The factory gives the job the
/// call's ID and its tenant, and the job runs in the tenant, as with Tenantry's `in_tenant`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TenantWebhookCall {
    /// The ID of the call's tenant. It is empty for a call of no tenant.
    pub tenant_id: String,
    /// Spatie's call, as Spatie stores it.
    pub call: WebhookCall,
}

impl TenantWebhookCall {
    /// The call `id` of the work's tenant, in the place of Spatie's `WebhookCall::find`, which
    /// finds the call of any tenant.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error) where the work has no tenant, and the database's error.
    pub async fn find(id: i64) -> laravel::Result<Option<Self>> {
        let tenant = Tenant::of_the_work()?;
        let call: Option<WebhookCall> = rows(&tenant).filter(db::col("id").eq(id)).first().await?;
        Ok(call.map(|call| Self {
            tenant_id: tenant.as_str().to_owned(),
            call,
        }))
    }

    /// Deletes the calls of the work's tenant older than `delete_after_days`, in the place of
    /// Spatie's `WebhookCall::prune`, which deletes the old calls of each tenant. `None` deletes
    /// none. It returns the number of calls it deleted.
    ///
    /// # Errors
    ///
    /// As [`find`](Self::find).
    pub async fn prune(delete_after_days: Option<u32>) -> laravel::Result<u64> {
        let tenant = Tenant::of_the_work()?;
        let Some(days) = delete_after_days else {
            return Ok(0);
        };
        let cutoff = laravel::now()
            .timestamp()
            .checked_sub(std::time::Duration::from_secs(u64::from(days) * 86_400))
            .map_err(|error| laravel::Error::msg(error.to_string()))?
            .strftime("%Y-%m-%d %H:%M:%S%.6f")
            .to_string();
        rows(&tenant)
            .filter(db::col("created_at").lt(cutoff))
            .delete()
            .await
    }
}

#[async_trait]
impl WebhookCallLookup for TenantWebhookCallModel {
    async fn exists(
        &self,
        name: &str,
        payload_key: &str,
        value: &str,
    ) -> Result<bool, WebhookError> {
        let tenant = tenant()?;
        Ok(rows(&tenant)
            .filter(db::col("name").eq(name))
            .filter(db::col(format!("payload->{payload_key}")).eq(value))
            .exists()
            .await?)
    }
}

#[async_trait]
impl WebhookCallModel for TenantWebhookCallModel {
    type Call = TenantWebhookCall;

    async fn store_webhook(
        &self,
        config: &WebhookConfig,
        request: &Request,
        attachments: &[Attachment],
    ) -> Result<TenantWebhookCall, WebhookError> {
        let tenant = tenant()?;
        let call = transaction(async |_| {
            let call = DatabaseWebhookCallModel
                .store_webhook(config, request, attachments)
                .await
                .map_err(laravel::Error::from)?;
            db::table(CALLS)
                .filter(db::col("id").eq(call.id))
                .update(db::values! { tenant_id: tenant.as_str() })
                .await?;
            Ok(call)
        })
        .await?;
        Ok(TenantWebhookCall {
            tenant_id: tenant.as_str().to_owned(),
            call,
        })
    }

    async fn save_exception(
        &self,
        call: &mut TenantWebhookCall,
        exception: Option<Value>,
    ) -> Result<(), WebhookError> {
        let tenant = tenant()?;
        if call.tenant_id != tenant.as_str() {
            return Err(framework(Error::OtherTenant));
        }
        let now = laravel::now().strftime("%Y-%m-%d %H:%M:%S%.6f").to_string();
        rows(&tenant)
            .filter(db::col("id").eq(call.call.id))
            .update(db::values! {
                exception: exception.as_ref().map(db::Json), updated_at: now.clone(),
            })
            .await?;
        call.call.exception = exception;
        call.call.updated_at = now;
        Ok(())
    }
}

fn tenant() -> Result<Tenant, WebhookError> {
    Tenant::of_the_work().map_err(framework)
}

fn framework(error: Error) -> WebhookError {
    WebhookError::Framework(error.into())
}

fn transaction<T, F>(work: F) -> Pin<Box<impl Future<Output = laravel::Result<T>>>>
where
    F: AsyncFnOnce(&mut db::Transaction<'_>) -> laravel::Result<T>,
{
    Box::pin(db::transaction(work))
}

fn rows(tenant: &Tenant) -> db::Builder {
    db::table(CALLS).filter(db::col(COLUMN).eq(tenant.as_str()))
}
