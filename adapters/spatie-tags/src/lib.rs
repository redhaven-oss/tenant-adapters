//! Tenants for [`spatie-laravel-tags`](https://crates.io/crates/spatie-laravel-tags).
//!
//! Each tenant has its own tags. A tenancy package says which tenant the work is for, through the
//! crate `redhaven-tenant-contract`, and this crate reads it. The application keeps Spatie's API: its
//! `Tags` of lookups and creates, its slugs, its translations, and its listener of deletes.
//!
//! The crate gives Spatie three parts:
//!
//! - [`TenantTag`], Spatie's tag in the table `tags` with a tenant column, `tenant_id`. It is
//!   Spatie's `TagModel`, whose query holds the tags of the work's tenant alone. So each lookup of
//!   Spatie's `Tags` of [`TenantTag`] sees one tenant, and each create writes the tenant's ID.
//! - [`TenantTaggable`], the tags of a model in the work's tenant, in the place of Spatie's
//!   `Taggable`, and [`HasTenantTags`], which gives one for each model.
//! - [`TenantTagQuery`], the filters of a query of models by their tags, in the place of Spatie's
//!   `TagQuery`.
//!
//! Spatie's table of assignments, `taggables`, has no tenant column. Each of its rows names a tag,
//! and the crate reads and writes only the rows of the tenant's tags. A foreign key deletes the row
//! with its tag.
//!
//! # Set up
//!
//! A migration of the application creates Spatie's tables with [`create_tables`]:
//!
//! ```no_run
//! pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
//!     redhaven_tenant_spatie_tags::create_tables(tx).await
//! }
//! ```
//!
//! An application that already ran Spatie's migration adds the tenant column with
//! [`add_tenant_columns`] in a new migration. Its tags then have no tenant.
//!
//! Each tagged model of the application names the crate's model:
//!
//! ```ignore
//! impl spatie_tags::HasTags for Post {
//!     type Tag = TenantTag;
//! }
//! ```
//!
//! The work tags with [`HasTenantTags::tenant_taggable`], and finds with [`TenantTagQuery`]:
//!
//! ```ignore
//! use redhaven_tenant_spatie_tags::{HasTenantTags, TenantTag, TenantTagQuery};
//!
//! let tags = spatie_tags::Tags::for_model::<TenantTag>("en")?;
//! post.tenant_taggable().attach_names(&tags, &["rust"], None).await?;
//! let posts = Post::query().with_any_tag_names(&tags, &["rust"], None).get().await?;
//! ```
//!
//! Spatie's provider and its `listen` work as they are.
//!
//! Four of Spatie's calls reach the tags of every tenant. The crate has one of its own in the
//! place of each:
//!
//! - [`TenantTaggable`] in the place of Spatie's `Taggable`, which takes a tag of any tenant.
//! - [`TenantTagQuery`] in the place of Spatie's `TagQuery`, whose filters by IDs and by types
//!   read the assignments of every tenant.
//! - [`TenantTag::types`] in the place of `Tags::types`, which lists the types of every tenant.
//! - [`TenantTag::set_order`] in the place of `Tags::set_order`, which writes a tag of any tenant.
//!
//! # Tenants
//!
//! Each read and each create finds the tenant from where the work is:
//!
//! - In a tenant, the tenant's tags.
//! - In central, the tags of no tenant: the platform's own.
//! - Without a tenancy package, all work outside a tenant has the tags of no tenant. So a program
//!   without one works as it does with Spatie alone.
//! - With a tenancy package, work in no tenant and not in central is [`Error::Outside`]. A task
//!   from `tokio::spawn` or `laravel::task::spawn` starts there, and so does a queued job on a
//!   worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the
//!   job its tenant, as with Tenantry's `in_tenant`.
//! - A scope that a later 1.x of `redhaven-tenant-contract` adds is [`Error::UnknownScope`].
//! - A tenant's ID has 1 to 63 characters. Any other ID is [`Error::InvalidTenant`].
//!
//! A create and each call of the crate return the error. A read through Spatie's `TagModel::query`
//! can't: it returns a query, not a result. So a read where a create fails finds no tag.
//!
//! The order of the tags is the tenant's own: a create gives the tag the place after the tenant's
//! last.
//!
//! This crate names `tags` to the tenancy package, so the delete of a tenant deletes the tenant's
//! tags. Their foreign key deletes their assignments.
//!
//! # Tenantry older than 0.12.1
//!
//! Tenantry 0.12.0 and earlier say nothing through `redhaven-tenant-contract`. Adding a crate doesn't update
//! the lock file, so an application that already has Tenantry can keep an earlier one. The provider
//! of an earlier Tenantry sets a section of the application's config, and this crate finds the
//! section. Then each create returns [`Error::OldTenantry`], and each read finds nothing.
//!
//! An application can call an earlier Tenantry's `run` and never add its provider. The work still
//! runs in the tenant. This crate sees no tenancy package, so the tenants share the tags of no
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

mod assignments;
mod error;
mod model;
mod query;
mod schema;
mod tenant;

pub use self::assignments::{HasTenantTags, TenantTaggable};
pub use self::error::Error;
pub use self::model::{TenantTag, TenantTags};
pub use self::query::TenantTagQuery;
pub use self::schema::{add_tenant_columns, create_tables};
