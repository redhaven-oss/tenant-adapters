//! Tenants for [`spatie-laravel-permission`](https://crates.io/crates/spatie-laravel-permission).
//!
//! Each tenant has its own roles and permissions. A tenancy package says which tenant the work is
//! for, through the crate `redhaven-tenant-contract`, and this crate reads it. The application keeps
//! Spatie's API: its registrar, its checks, its middleware, and its events.
//!
//! The crate gives three models of Spatie's tables, with a tenant column, `tenant_id`:
//!
//! - [`TenantRole`], the table `roles`, for an application without teams.
//! - [`TenantTeamRole`], the table `roles` with its column `team_id`, for an application with
//!   teams.
//! - [`TenantPermission`], the table `permissions`.
//!
//! Spatie reads each role and each permission through the model's `GrantModel::query`. Here that
//! query holds the rows of the work's tenant alone. So each lookup, each list, and each check of
//! Spatie sees one tenant. Each create writes the tenant's ID.
//!
//! Spatie's other tables hold no tenant column: `role_has_permissions`, `model_has_roles`, and
//! `model_has_permissions`. Each of their rows names a role or a permission, and Spatie reads it
//! only through the role or the permission. A foreign key deletes the row with its role or its
//! permission.
//!
//! # Set up
//!
//! A migration of the application creates Spatie's tables with [`create_tables`]:
//!
//! ```no_run
//! pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
//!     redhaven_tenant_spatie_permission::create_tables(tx).await
//! }
//! ```
//!
//! An application that already ran Spatie's migration adds the tenant column with
//! [`add_tenant_columns`] in a new migration. Its rows then have no tenant.
//!
//! The provider names the model:
//!
//! ```ignore
//! providers.add(spatie_permission::service_provider::<User, TenantRole>());
//! ```
//!
//! The work resolves `spatie_permission::Registrar<TenantRole>`, or [`TenantRegistrar`]:
//!
//! ```no_run
//! # use laravel::auth::Authenticatable;
//! # async fn check<U: laravel::model::Model + Authenticatable>(user: &U) -> laravel::Result<bool>
//! # where U::Id: ToString {
//! use redhaven_tenant_spatie_permission::TenantRegistrar;
//!
//! let registrar = laravel::resolve::<TenantRegistrar>().await?;
//! registrar.for_model(user)?.check_permission_to("edit articles").await
//! # }
//! ```
//!
//! Three of Spatie's calls name Spatie's own models, or every tenant. The crate has one of its own
//! in the place of each:
//!
//! - [`HasTenantRoles`] in the place of Spatie's `HasRoles`. The helpers of [`TenantRole`] and
//!   [`TenantTeamRole`] in the place of those of Spatie's `Role` and `TeamRole`.
//! - [`TenantPermission::names`] in the place of `Registrar::cached_permission_names`, which lists
//!   the names of every tenant.
//! - [`delete_model_assignments`] in the place of `Registrar::delete_model_assignments`, which
//!   deletes a model's assignments in every tenant.
//!
//! # Tenants
//!
//! Each read and each create finds the tenant from where the work is:
//!
//! - In a tenant, the tenant's roles and permissions.
//! - In central, the roles and permissions of no tenant: the platform's own.
//! - Without a tenancy package, all work outside a tenant has the roles and permissions of no
//!   tenant. So a program without one works as it does with Spatie alone.
//! - With a tenancy package, work in no tenant and not in central is [`Error::Outside`]. A task
//!   from `tokio::spawn` or `laravel::task::spawn` starts there, and so does a queued job on a
//!   worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the
//!   job its tenant, as with Tenantry's `in_tenant`.
//! - A scope that a later 1.x of `redhaven-tenant-contract` adds is [`Error::UnknownScope`].
//! - A tenant's ID has 1 to 63 characters. Any other ID is [`Error::InvalidTenant`].
//!
//! A create returns the error. A read can't: Spatie's `GrantModel::query` returns a query, not a
//! result. So a read where a create fails finds no role and no permission. Each check denies, and
//! each assign fails with Spatie's `RoleDoesNotExist` or `PermissionDoesNotExist`.
//!
//! This crate names `roles` and `permissions` to the tenancy package, so the delete of a tenant
//! deletes the tenant's roles and permissions. Their foreign keys delete the rows of the other three
//! tables.
//!
//! # Tenantry older than 0.12.1
//!
//! Tenantry 0.12.0 and earlier say nothing through `redhaven-tenant-contract`. Adding a crate doesn't update
//! the lock file, so an application that already has Tenantry can keep an earlier one. The provider
//! of an earlier Tenantry sets a section of the application's config, and this crate finds the
//! section. Then each create returns [`Error::OldTenantry`], and each read finds nothing.
//!
//! An application can call an earlier Tenantry's `run` and never add its provider. The work still
//! runs in the tenant. This crate sees no tenancy package, so the tenants share the roles and the
//! permissions of no tenant, with no error.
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
mod helpers;
mod models;
mod schema;
mod tenant;

pub use self::error::Error;
pub use self::helpers::HasTenantRoles;
pub use self::models::{
    TenantPermission, TenantRegistrar, TenantRole, TenantTeamRole, delete_model_assignments,
};
pub use self::schema::{add_tenant_columns, create_tables};
