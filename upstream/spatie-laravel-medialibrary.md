# Requests to spatie/laravel-medialibrary-rust

Checked against `spatie-laravel-medialibrary` 0.1.13. Each section below is one issue: its heading is the title, and the rest is the body.

The adapter is `redhaven-tenant-spatie-medialibrary`. It holds each tenant's media in the same tables, with a `tenant_id` column, and puts its files under the tenant's directory. It reads the tenant from `redhaven-tenant`, and changes no code of the package.

## 1. Expose the migrations as functions

Gap: ML-1.

**What happens now.** `service_provider()`, in `src/library/mod.rs`, embeds `migrations/2026_11_30_000000_create_media_table.rs` and `migrations/2026_12_01_000001_create_temporary_uploads.rs` with `spatie_package_tools::migrations!`. An application can only skip them, with `without_migrations()`.

**What it costs.** A tenancy package runs each tenant's migrations itself. Tenantry's `TenantMigrations` can't take the framework's `db::Migrations`, so a tenant can't run Spatie's migrations. The adapter copies both tables, and a test checks the copy against Spatie's migrations. A release that changes a table fails that test, and needs a new release of the adapter.

**The hook.** The two steps as public functions, which the embedded migrations call:

```rust
pub mod schema {
    pub async fn create_media_table(tx: &mut Transaction<'_>) -> laravel::Result<()>;
    pub async fn create_temporary_uploads_table(tx: &mut Transaction<'_>) -> laravel::Result<()>;
}
```

**What the adapter does with it.** `create_tables` calls the two functions, then adds the tenant columns. The copy and its test go.

## 2. Make the stored form of an owner's key public

Gap: none of the roadmap. A row of the Upstream limits table.

**What happens now.** `ModelRef::stored_key`, in `src/media.rs`, writes an owner's key as JSON. It is `pub(crate)`, as is `keys_by_kind`, in `src/repository.rs`.

**What it costs.** The adapter has a `Repository` of its own, which writes and reads an owner's key in that column. It writes the key as JSON, as Spatie does. A release that changes the form breaks the reads of an owner's media, with no compile error.

**The hook.** `ModelRef::stored_key` becomes public, and its form is part of the API.

**What the adapter does with it.** It calls `stored_key` in place of its own copy.

## 3. Let `PathGenerator` fail

Gap: none of the roadmap. A row of the Upstream limits table.

**What happens now.** `PathGenerator::directory(&self, media: &Media) -> String`, in `src/storage.rs`, can't return an error.

**What it costs.** The adapter's generator puts a tenant's files under the tenant's directory. Where it finds no tenant, or an ID that names no single directory, it has no error to return. It returns Spatie's path, and relies on the repository having refused the work before then.

**The hook.** A fallible method, whose default calls the current one:

```rust
pub trait PathGenerator: Send + Sync {
    fn directory(&self, media: &Media) -> String;

    fn try_directory(&self, media: &Media) -> Result<String> {
        Ok(self.directory(media))
    }
}
```

The conversions' and the responsive images' directories get the same pair. The library calls the fallible ones.

**What the adapter does with it.** Its generator returns the adapter's error where it finds no tenant. A test of `tests/tenants.rs` checks it.

## 4. Let `TemporaryUploadModel::upload_query` fail

Gap: ML-3.

**What happens now.** `TemporaryUploadModel::upload_query() -> Builder<Self>`, in `src/uploads/model.rs`, can't return an error.

**What it costs.** Outside a tenant, the adapter returns a query that matches no upload. A read finds nothing, and the application gets no error.

**The hook.** As for the media query, a fallible method whose default calls the current one:

```rust
fn try_upload_query() -> Result<Builder<Self>> {
    Ok(Self::upload_query())
}
```

**What the adapter does with it.** It returns the adapter's error outside a tenant. A test of `tests/tenants.rs` checks it.

## 5. Delete the file of a failed add when the find fails too

Gap: ML-6.

**What happens now.** In `src/library/file_adder.rs`, a failed add deletes its file when `repository.find(media.id)` says the row is gone:

```rust
if !media.original_path.is_empty() && library.repository.find(media.id).await?.is_none() {
    ExactFileRemover.remove(&media).await?;
}
```

When the find itself fails, its `?` returns that error, and the file stays.

**What it costs.** With a database for each tenant, an add that runs while its tenant is deleted fails on the dropped database. Its find fails the same way, so the file stays on the disk, with no row.

**The fix.** Only an `AfterCommitError` leaves the row in the database. Any other error rolled the transaction back, so the row is gone without a find:

```rust
if let Err(error) = result {
    let durable = error.downcast_ref::<laravel::db::AfterCommitError>().is_some();
    if !durable && !media.original_path.is_empty() {
        ExactFileRemover.remove(&media).await?;
    }
    return Err(error.into());
}
```

**What the adapter does with it.** Nothing of its code. The fault of `tests/lifecycle.rs` with a database for each tenant goes, and so does its entry in the roadmap.
