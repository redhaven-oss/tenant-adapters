use laravel::db::{Driver, Transaction};

use crate::tenant::{CALLS, COLUMN};

/// Creates Spatie's table `webhook_calls`, with its tenant column.
///
/// Call it from a migration of the application, on each database that holds the tenants' calls,
/// and register Spatie's provider with `without_migrations()`:
///
/// ```no_run
/// pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
///     redhaven_tenant_spatie_webhook_client::create_tables(tx).await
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
        .create(CALLS, |table| {
            table.id();
            table.string("name");
            table.text("url");
            table.json("headers");
            table.json("payload");
            table.json("attachments").nullable();
            table.json("exception").nullable();
            table.string("created_at").index();
            table.string("updated_at");
        })
        .await?;
    add_tenant_columns(tx).await
}

/// Adds the column `tenant_id` to Spatie's `webhook_calls`, for an application that already ran
/// Spatie's migration.
///
/// The column holds the ID of each call's tenant, of 63 characters at most. Each call that the
/// table holds gets an empty ID: a call of no tenant. With a tenancy package, only work in central
/// reads those calls.
///
/// The table gets two indexes with the tenant first: on the name, which a profile's lookup reads,
/// and on the time of the call, which the prune reads.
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
        .alter(CALLS, |table| {
            let column = table.string(COLUMN).length(63).default("");
            if let Some(collation) = exact {
                column.collation(collation);
            }
            table.index([COLUMN, "name"]);
            table.index([COLUMN, "created_at"]);
        })
        .await
}
