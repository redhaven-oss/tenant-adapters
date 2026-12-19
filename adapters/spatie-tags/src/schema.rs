use laravel::db::{Driver, Transaction};

use crate::tenant::{COLUMN, TAGS};

/// Creates Spatie's tables `tags` and `taggables`, with the tenant column of `tags`.
///
/// Call it from a migration of the application, on each database that holds the tenants' tags:
///
/// ```no_run
/// pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
///     redhaven_tenant_spatie_tags::create_tables(tx).await
/// }
/// ```
///
/// It runs Spatie's `spatie_tags::migrate`, then [`add_tenant_columns`]. The table of assignments
/// has no tenant column: its foreign key deletes each assignment with its tag.
///
/// The tables this function creates never change. A later release that changes them adds a
/// function of its own, for a new migration file. So a migration that ran never changes what it
/// means.
///
/// # Errors
///
/// When a statement of the migration fails.
pub async fn create_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    spatie_tags::migrate(tx).await?;
    add_tenant_columns(tx).await
}

/// Adds the column `tenant_id` to Spatie's `tags`, for an application that already ran Spatie's
/// migration.
///
/// The column holds the ID of each tag's tenant, of 63 characters at most. Each tag that the table
/// holds gets an empty ID: a tag of no tenant. With a tenancy package, only work in central reads
/// those tags. Move each to its tenant first, as in
/// `UPDATE tags SET tenant_id = 'acme' WHERE id IN (7, 8)`.
///
/// The table gets two indexes with the tenant first: on the type, which each lookup reads, and on
/// the place in the order, which each list and each create read.
///
/// On MySQL and MariaDB, the tenant column compares each character exactly, as on PostgreSQL and
/// SQLite, so `acme` and `Acme` are two tenants.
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
    tx.schema()
        .alter(TAGS, |table| {
            let column = table.string(COLUMN).length(63).default("");
            if let Some(collation) = exact {
                column.collation(collation);
            }
            table.index([COLUMN, "type"]);
            table.index([COLUMN, "order_column"]);
        })
        .await
}
