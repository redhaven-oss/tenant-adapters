use laravel::db::{Driver, Transaction};

use crate::tenant::{ACTIVITIES, COLUMN};

/// Creates Spatie's table `activity_log`, with its tenant column.
///
/// Call it from a migration of the application, on each database that holds the tenants'
/// activities, and register Spatie's provider with `without_migrations()`:
///
/// ```no_run
/// pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
///     redhaven_tenant_spatie_activitylog::create_tables(tx).await
/// }
/// ```
///
/// It creates the table of Spatie's migration, then runs [`add_tenant_columns`]. Spatie gives its
/// migration to the application's provider alone, not as a function. So a tenant's database, which
/// runs the tenancy package's migrations, needs this one.
///
/// The table this function creates never changes. A later release that changes it adds a function
/// of its own, for a new migration file. So a migration that ran never changes what it means.
///
/// # Errors
///
/// When a statement of the migration fails.
pub async fn create_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create(ACTIVITIES, |table| {
            table.id();
            table.string("log_name").nullable().index();
            table.text("description");
            table.string("subject_type").nullable();
            table.string("subject_id").nullable();
            table.string("causer_type").nullable();
            table.string("causer_id").nullable();
            table.string("event").nullable();
            table.json("attribute_changes");
            table.json("properties");
            table.timestamps();
            table.index(["subject_type", "subject_id"]);
            table.index(["causer_type", "causer_id"]);
            table.index(["created_at"]);
        })
        .await?;
    add_tenant_columns(tx).await
}

/// Adds the column `tenant_id` to Spatie's `activity_log`, for an application that already ran
/// Spatie's migration.
///
/// The column holds the ID of each activity's tenant, of 63 characters at most. Each activity that
/// the table holds gets an empty ID: an activity of no tenant. With a tenancy package, only work in
/// central reads those activities. Move each to its tenant first, as in
/// `UPDATE activity_log SET tenant_id = 'acme' WHERE causer_id = '7'`.
///
/// The table gets three indexes with the tenant first: on the subject, on the causer, and on the
/// time of the activity, which the clean reads.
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
        .alter(ACTIVITIES, |table| {
            let column = table.string(COLUMN).length(63).default("");
            if let Some(collation) = exact {
                column.collation(collation);
            }
            table.index([COLUMN, "subject_type", "subject_id"]);
            table.index([COLUMN, "causer_type", "causer_id"]);
            table.index([COLUMN, "created_at"]);
        })
        .await
}
