/// Why the crate stopped the work on the webhook calls.
///
/// Each error of [`TenantWebhookCall`](crate::TenantWebhookCall) reaches the caller in a
/// [`laravel::Error`]. Each error of [`TenantWebhookCallModel`](crate::TenantWebhookCallModel)
/// reaches Spatie's processor as Spatie's `Error::Framework`, around a [`laravel::Error`] that
/// holds it. `downcast_ref::<redhaven_tenant_spatie_webhook_client::Error>()` on that
/// [`laravel::Error`] reads it back.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The program has a tenancy package, and the work is in no tenant and not in central. So the
    /// webhook call has no tenant.
    ///
    /// A task from `tokio::spawn` or `laravel::task::spawn` starts outside, and so does a queued job
    /// on a worker.
    #[error(
        "the work on the webhook calls is in no tenant and not in central; run it in its tenant \
         with the tenancy package: a queued job carries its tenant, and a task keeps it only when \
         the tenancy package spawns it"
    )]
    Outside,
    /// The work is in a tenant whose ID is empty, or has more than 63 characters. The message
    /// leaves the ID out.
    #[error(
        "the work on the webhook calls is in a tenant whose ID has {length} characters, and a \
         tenant's ID has 1 to 63; give each tenant an ID of 1 to 63 characters"
    )]
    InvalidTenant {
        /// The number of characters of the tenant's ID.
        length: usize,
    },
    /// The work is in a scope of `redhaven-tenant-contract` that this version of the crate doesn't know. A
    /// later 1.x release of `redhaven-tenant-contract` can add one.
    #[error(
        "the work on the webhook calls is in a scope of `redhaven-tenant-contract` that this version of \
         `redhaven-tenant-spatie-webhook-client` doesn't know; update \
         `redhaven-tenant-spatie-webhook-client`"
    )]
    UnknownScope,
    /// A save of a call's error, where the work's tenant has no such call: the call is of another
    /// tenant. With a database for each tenant, a call read in one tenant has the key of a row of
    /// another.
    #[error(
        "the save of the error is of a webhook call that the work's tenant doesn't have; read the \
         call again in its own tenant with `TenantWebhookCall::find`, and dispatch it there"
    )]
    OtherTenant,
}
