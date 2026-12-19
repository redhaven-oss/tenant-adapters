use laravel::db::{Driver, Transaction};
use spatie_permission::PermissionConfig;

use crate::models::{TenantRole, TenantTeamRole};
use crate::tenant::{COLUMN, PERMISSIONS, ROLES};

/// Creates Spatie's five tables, with the tenant column of `roles` and `permissions`.
///
/// Call it from a migration of the application, on the database that holds the tenants' roles:
///
/// ```no_run
/// pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
///     redhaven_tenant_spatie_permission::create_tables(tx).await
/// }
/// ```
///
/// It runs Spatie's `migrate_for`, with [`TenantTeamRole`] when the application's
/// `PermissionConfig` has teams, and with [`TenantRole`] when it doesn't. Then it runs
/// [`add_tenant_columns`].
///
/// The tables this function creates never change. A later release that changes them adds a
/// function of its own, for a new migration file. So a migration that ran never changes what it
/// means.
///
/// # Errors
///
/// When a statement of the migration fails.
pub async fn create_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if teams() {
        spatie_permission::migrate_for::<TenantTeamRole>(tx).await?;
    } else {
        spatie_permission::migrate_for::<TenantRole>(tx).await?;
    }
    add_tenant_columns(tx).await
}

/// Adds the column `tenant_id` to Spatie's `roles` and `permissions`, for an application that
/// already ran Spatie's migration.
///
/// The column holds the ID of each row's tenant, of 63 characters at most. Each row that the tables
/// hold gets an empty ID: a role or a permission of no tenant. With a tenancy package, only work in
/// central reads those rows. Move each to its tenant first, as in
/// `UPDATE roles SET tenant_id = 'acme' WHERE id IN (7, 8)`.
///
/// Spatie's unique index on a name and its guard becomes a unique index on the tenant, the name,
/// and the guard, so two tenants can each have a role `admin`. With teams, the role's index holds
/// its team too. On MySQL and MariaDB, the tenant column compares each character exactly, as on
/// PostgreSQL and SQLite, so `acme` and `Acme` are two tenants.
///
/// # Errors
///
/// When a statement of the migration fails.
pub async fn add_tenant_columns(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let exact = match tx.driver() {
        Driver::MySql => Some("utf8mb4_0900_bin"),
        Driver::MariaDb => Some("utf8mb4_nopad_bin"),
        _ => None,
    };
    let team: &[&str] = if teams() { &["team_id"] } else { &[] };
    for (table, team) in [(PERMISSIONS, &[][..]), (ROLES, team)] {
        tx.schema()
            .alter(table, |table| {
                let column = table.string(COLUMN).length(63).default("");
                if let Some(collation) = exact {
                    column.collation(collation);
                }
                let spatie: Vec<&str> =
                    team.iter().copied().chain(["name", "guard_name"]).collect();
                table.drop_unique(spatie.clone());
                table.unique([&[COLUMN][..], &spatie].concat());
            })
            .await?;
    }
    Ok(())
}

fn teams() -> bool {
    laravel::config()
        .get::<PermissionConfig>()
        .is_some_and(|config| config.teams)
}
