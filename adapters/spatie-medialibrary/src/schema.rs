use laravel::db::{Driver, Transaction};

use crate::tenant::{COLUMN, MEDIA, UPLOADS};

/// Creates Spatie's tables `media` and `temporary_uploads`, with their tenant columns.
///
/// Call it from a migration of the application, on each database that holds the tenants' media,
/// and register Spatie's provider with `without_migrations()`:
///
/// ```no_run
/// pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
///     redhaven_tenant_spatie_medialibrary::create_tables(tx).await
/// }
/// ```
///
/// It creates the tables of Spatie's two migrations, then runs [`add_tenant_columns`]. Spatie
/// gives its migrations to the application's provider alone, not as a function. So a tenant's
/// database, which runs the tenancy package's migrations, needs this one.
///
/// The tables this function creates never change. A later release that changes them adds a
/// function of its own, for a new migration file. So a migration that ran never changes what it
/// means.
///
/// # Errors
///
/// When a statement of the migration fails.
pub async fn create_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create(MEDIA, |table| {
            table.id();
            table.string("owner_kind");
            table.string("owner_id");
            table.string("collection_name");
            table.big_integer("revision");
            table.json("data");
            table.index(["owner_kind", "owner_id", "collection_name"]);
        })
        .await?;
    tx.schema()
        .create(UPLOADS, |table| {
            table.id();
            table.string("session_id");
            table.string("uuid").nullable().unique();
            table.big_integer("media_id").nullable();
            table.big_integer("uploaded_at");
            table.index(["uploaded_at"]);
        })
        .await?;
    add_tenant_columns(tx).await
}

/// Adds the column `tenant_id` to Spatie's `media` and `temporary_uploads`, for an application
/// that already ran Spatie's migrations.
///
/// The column holds the ID of each row's tenant, of 63 characters at most. Each row that the tables
/// hold gets an empty ID: a media item of no tenant. With a tenancy package, only work in central
/// reads those rows. Move each to its tenant first, as in
/// `UPDATE media SET tenant_id = 'acme' WHERE id IN (7, 8)`, and move its files to the tenant's
/// directory.
///
/// Each table gets an index with the tenant first: on the owner for `media`, and on the time of
/// the upload for `temporary_uploads`. The owner's index leaves out the collection, because
/// MySQL's index of four strings would be longer than its limit.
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
    for (table, index) in [
        (MEDIA, &["owner_kind", "owner_id"][..]),
        (UPLOADS, &["uploaded_at"][..]),
    ] {
        tx.schema()
            .alter(table, |table| {
                let column = table.string(COLUMN).length(63).default("");
                if let Some(collation) = exact {
                    column.collation(collation);
                }
                table.index([&[COLUMN][..], index].concat());
            })
            .await?;
    }
    Ok(())
}
