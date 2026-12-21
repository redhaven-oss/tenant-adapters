//! Tenants for [`spatie-laravel-webhook-client`](https://crates.io/crates/spatie-laravel-webhook-client).
//!
//! Each tenant has its own webhook calls. A tenancy package says which tenant the work is for,
//! through the crate `redhaven-tenant-contract`, and this crate reads it. The application keeps Spatie's
//! API: its processor, its signature validators, its profiles, its responses, and its jobs.
//!
//! The crate gives Spatie two parts:
//!
//! - [`TenantWebhookCallModel`], Spatie's `WebhookCallModel` of the table `webhook_calls` with a
//!   tenant column, `tenant_id`. Each store writes the work's tenant, and each lookup of a profile
//!   reads the calls of the work's tenant alone.
//! - [`TenantWebhookCall`], the call that the job gets: Spatie's `WebhookCall`, and its tenant. Its
//!   `find` and its `prune` read and delete the calls of the work's tenant alone.
//!
//! # Set up
//!
//! A migration of the application creates Spatie's table with [`create_tables`]:
//!
//! ```no_run
//! pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
//!     redhaven_tenant_spatie_webhook_client::create_tables(tx).await
//! }
//! ```
//!
//! An application that already ran Spatie's migration adds the tenant column with
//! [`add_tenant_columns`] in a new migration. Its calls then have no tenant. Spatie's provider runs
//! no migration of its own: register it with `without_migrations()`.
//!
//! The route of the webhook is in the tenant, as a tenancy package's middleware puts it, and its
//! processor takes the crate's model. The job carries the call's ID and its tenant, as with
//! Tenantry's `in_tenant`, and finds the call again with [`TenantWebhookCall::find`]:
//!
//! ```ignore
//! use redhaven_tenant_spatie_webhook_client::{TenantWebhookCall, TenantWebhookCallModel};
//! use spatie_laravel_webhook_client::{QueuedJob, WebhookProcessor};
//!
//! let job = QueuedJob::new(|call: TenantWebhookCall| ProcessPayment {
//!     call_id: call.call.id,
//!     tenant_id: call.tenant_id.parse().ok(),
//! });
//! let processor = WebhookProcessor::new(config, TenantWebhookCallModel, job);
//! ```
//!
//! # Tenants
//!
//! Each store, lookup, and save finds the tenant from where the work is:
//!
//! - In a tenant, the tenant's calls.
//! - In central, the calls of no tenant: the platform's own.
//! - Without a tenancy package, all work outside a tenant has the calls of no tenant. So a program
//!   without one works as it does with Spatie alone.
//! - With a tenancy package, work in no tenant and not in central is [`Error::Outside`]. A task
//!   from `tokio::spawn` or `laravel::task::spawn` starts there, and so does a queued job on a
//!   worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the
//!   job its tenant, as with Tenantry's `in_tenant`.
//! - A scope that a later 1.x of `redhaven-tenant-contract` adds is [`Error::UnknownScope`].
//! - A tenant's ID has 1 to 63 characters. Any other ID is [`Error::InvalidTenant`].
//!
//! A save of the error of a call of another tenant is [`Error::OtherTenant`].
//!
//! This crate names `webhook_calls` to the tenancy package, so the delete of a tenant deletes the
//! tenant's calls.
//!
//! # Tenantry older than 0.12.1
//!
//! Tenantry 0.12.0 and earlier say nothing through `redhaven-tenant-contract`. Adding a crate doesn't update
//! the lock file, so an application that already has Tenantry can keep an earlier one. The provider
//! of an earlier Tenantry sets a section of the application's config, and this crate finds the
//! section. Then each store, lookup, save, find, and prune returns [`Error::OldTenantry`].
//!
//! An application can call an earlier Tenantry's `run` and never add its provider. The work still
//! runs in the tenant. This crate sees no tenancy package, so the tenants share the calls of no
//! tenant, with no error.
//!
//! The README lists the limits, and what the crate does where Spatie has no hook.

#![warn(
    missing_docs,
    unreachable_pub,
    clippy::allow_attributes,
    clippy::dbg_macro,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::panic,
    clippy::print_stderr,
    clippy::print_stdout,
    clippy::todo,
    clippy::unimplemented,
    clippy::unwrap_used
)]

mod error;
mod model;
mod schema;
mod tenant;

pub use self::error::Error;
pub use self::model::{TenantWebhookCall, TenantWebhookCallModel};
pub use self::schema::{add_tenant_columns, create_tables};
