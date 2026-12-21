//! Tenants for [`spatie-laravel-activitylog`](https://crates.io/crates/spatie-laravel-activitylog).
//!
//! Each tenant has its own activity log. A tenancy package says which tenant the work is for,
//! through the crate `redhaven-tenant-contract`, and this crate reads it. The application keeps Spatie's
//! API: its logger, its observers of model events, its options, and its hooks.
//!
//! The crate gives Spatie two parts:
//!
//! - [`TenantActivity`], Spatie's activity in the table `activity_log` with a tenant column,
//!   `tenant_id`. It is Spatie's `ActivityRecord`, so each insert writes the work's tenant, and
//!   each clean deletes the activities of the work's tenant alone.
//! - [`TenantActivityQuery`], the read of the work's tenant's activities, with the filters of
//!   Spatie's `ActivityQuery`.
//!
//! # Set up
//!
//! A migration of the application creates Spatie's table with [`create_tables`], and Spatie's
//! provider runs no migration of its own:
//!
//! ```no_run
//! pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
//!     redhaven_tenant_spatie_activitylog::create_tables(tx).await
//! }
//! ```
//!
//! An application that already ran Spatie's migration adds the tenant column with
//! [`add_tenant_columns`] in a new migration. Its activities then have no tenant.
//!
//! The application gives Spatie's provider and observers the model:
//!
//! ```ignore
//! use redhaven_tenant_spatie_activitylog::TenantActivity;
//!
//! providers.add(spatie_activitylog::service_provider_with_model::<TenantActivity>().without_migrations());
//! spatie_activitylog::observe_with_model::<Article, TenantActivity>(events);
//! ```
//!
//! It logs with `ModelActivityLog<TenantActivity>`, and reads with [`TenantActivityQuery`].
//! Spatie's `ModelActivityLog::query` reads the table with no hook: in one database it reads the
//! activities of each tenant.
//!
//! # Tenants
//!
//! Each log, read, and clean finds the tenant from where the work is:
//!
//! - In a tenant, the tenant's activities.
//! - In central, the activities of no tenant: the platform's own.
//! - Without a tenancy package, all work outside a tenant has the activities of no tenant. So a
//!   program without one works as it does with Spatie alone.
//! - With a tenancy package, work in no tenant and not in central is [`Error::Outside`]. A queued
//!   job on a worker starts there, and so does a task from `tokio::spawn` and the command
//!   `activitylog:clean`.
//! - A scope that a later 1.x of `redhaven-tenant-contract` adds is [`Error::UnknownScope`].
//! - A tenant's ID has 1 to 63 characters. Any other ID is [`Error::InvalidTenant`].
//!
//! Each error comes back as Spatie's `Error::Framework`, around a `laravel::Error` that holds it.
//! An activity that names its own `tenant_id` in its extra columns is Spatie's
//! `Error::ReservedColumn`.
//!
//! This crate names `activity_log` to the tenancy package, so the delete of a tenant deletes the
//! tenant's activities.
//!
//! # Tenantry older than 0.12.1
//!
//! Tenantry 0.12.0 and earlier say nothing through `redhaven-tenant-contract`. Adding a crate doesn't update
//! the lock file, so an application that already has Tenantry can keep an earlier one. The provider
//! of an earlier Tenantry sets a section of the application's config, and this crate finds the
//! section. Then each log, read, and clean returns [`Error::OldTenantry`].
//!
//! An application can call an earlier Tenantry's `run` and never add its provider. The work still
//! runs in the tenant. This crate sees no tenancy package, so the tenants share the activities of
//! no tenant, with no error.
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
mod query;
mod schema;
mod tenant;

pub use self::error::Error;
pub use self::model::TenantActivity;
pub use self::query::TenantActivityQuery;
pub use self::schema::{add_tenant_columns, create_tables};
