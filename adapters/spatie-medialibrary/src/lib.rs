//! Tenants for [`spatie-laravel-medialibrary`](https://crates.io/crates/spatie-laravel-medialibrary).
//!
//! Each tenant has its own media: its rows and its files. A tenancy package says which tenant the
//! work is for, through the crate `redhaven-tenant-contract`, and this crate reads it. The application keeps
//! Spatie's API: its `MediaLibrary`, its collections, its conversions, and its events.
//!
//! The crate gives Spatie three parts:
//!
//! - [`TenantRepository`], Spatie's persistence of media in [`TenantMedia`], the table `media`
//!   with a tenant column, `tenant_id`. Each statement holds the rows of the work's tenant alone.
//! - [`TenantPathGenerator`], which puts each file of a tenant's media in the directory
//!   `tenants/` and the tenant's ID, on each disk.
//! - [`TenantTemporaryUpload`], the table `temporary_uploads` with a tenant column, for Spatie's
//!   `TemporaryUploads`.
//!
//! [`tenant_library`] gives a `MediaLibrary` the first two.
//!
//! # Set up
//!
//! A migration of the application creates Spatie's tables with [`create_tables`], and Spatie's
//! provider runs no migration of its own:
//!
//! ```no_run
//! pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
//!     redhaven_tenant_spatie_medialibrary::create_tables(tx).await
//! }
//! ```
//!
//! An application that already ran Spatie's migrations adds the tenant columns with
//! [`add_tenant_columns`] in a new migration. Its rows then have no tenant.
//!
//! The application registers one library, with the tenants:
//!
//! ```ignore
//! let mut library = MediaLibrary::new();
//! redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);
//! services.instance(library);
//! ```
//!
//! # Tenants
//!
//! Each read and each write finds the tenant from where the work is:
//!
//! - In a tenant, the tenant's media, in the tenant's directory.
//! - In central, the media of no tenant: the platform's own, at Spatie's paths.
//! - Without a tenancy package, all work outside a tenant has the media of no tenant. So a program
//!   without one works as it does with Spatie alone.
//! - With a tenancy package, work in no tenant and not in central is [`Error::Outside`]. A queued
//!   job on a worker starts there, and so does a task from `tokio::spawn`. Spatie queues its
//!   conversions, so give its jobs their tenant, as with Tenantry's `in_tenant` in a job of
//!   `MediaLibrary::conversion_job`.
//! - A scope that a later 1.x of `redhaven-tenant-contract` adds is [`Error::UnknownScope`].
//! - A tenant's ID has 1 to 63 characters. Any other ID is [`Error::InvalidTenant`]. It names a
//!   directory, so an ID of `.` or `..`, or with `/`, `\`, or a control character, is
//!   [`Error::UnsafeTenant`].
//!
//! Each error comes back as the source of Spatie's `Error::Framework`. The temporary uploads' query
//! can't return one: there, the work finds no upload, and each create returns the error.
//!
//! This crate names `media` and `temporary_uploads` to the tenancy package, so the delete of a
//! tenant deletes the tenant's rows. Tenantry's delete also deletes the directory `tenants/` and
//! the tenant's ID from each disk, which holds the tenant's files.
//!
//! # Tenantry older than 0.12.1
//!
//! Tenantry 0.12.0 and earlier say nothing through `redhaven-tenant-contract`. Adding a crate doesn't update
//! the lock file, so an application that already has Tenantry can keep an earlier one. The provider
//! of an earlier Tenantry sets a section of the application's config, and this crate finds the
//! section. Then each read and each write returns [`Error::OldTenantry`].
//!
//! An application can call an earlier Tenantry's `run` and never add its provider. The work still
//! runs in the tenant. This crate sees no tenancy package, so the tenants share the media of no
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
mod library;
mod models;
mod paths;
mod repository;
mod schema;
mod tenant;

pub use self::error::Error;
pub use self::library::tenant_library;
pub use self::models::{TenantMedia, TenantTemporaryUpload};
pub use self::paths::TenantPathGenerator;
pub use self::repository::TenantRepository;
pub use self::schema::{add_tenant_columns, create_tables};
