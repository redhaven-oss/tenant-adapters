# redhaven-tenant-spatie-medialibrary

Tenants for [`spatie-laravel-medialibrary`](https://crates.io/crates/spatie-laravel-medialibrary), Spatie's port of laravel-medialibrary to Laravel Rust.

Each tenant has its own media: its rows and its files. A tenancy package says which tenant the work is for, through [`redhaven-tenant-contract`](https://crates.io/crates/redhaven-tenant-contract), and this crate reads it. The application keeps Spatie's API: its `MediaLibrary`, its collections, its conversions, its uploads, and its events.

## How a tenant maps onto Spatie's tables and disks

- `media` and `temporary_uploads` have a column `tenant_id`. It holds the tenant's ID, or `''` for a row of no tenant.
- Each table has an index that starts with `tenant_id`, beside Spatie's own.
- `TenantRepository` is Spatie's `Repository`, over `TenantMedia`. Each statement holds the rows of the work's tenant alone, so a media item's key names a row of the work's tenant.
- `TenantPathGenerator` puts each file of a tenant's media in the directory `tenants/` and the tenant's ID, on each disk: `tenants/acme/7/<uuid>/photo.png`. A media item of no tenant keeps Spatie's path, `7/<uuid>/photo.png`.
- `TenantTemporaryUpload` is Spatie's `TemporaryUploadModel`. Its query holds the tenant's uploads, and its create writes the tenant's ID.
- With a database for each tenant, each database has its own tables, and `tenant_id` holds the tenant's ID there too.

The crate names `media` and `temporary_uploads` to the tenancy package with `tenant_table!`. So the delete of a tenant deletes its rows. Tenantry's delete also deletes the directory `tenants/<id>` from each disk, which holds the tenant's files.

## Set up

```toml
[dependencies]
redhaven-tenant-spatie-medialibrary = { version = "0.2", features = ["database-postgres"] }
spatie-laravel-medialibrary = "0.1"
redhaven-tenantry = "0.17"
```

The crate adapts Spatie's package, so the application adds both. The jobs below use Tenantry. Another tenancy package that speaks `redhaven-tenant-contract` has its own way to run a job in its tenant.

Each feature turns on the driver of the same name in `laravel-rust`: `database-mysql`, `database-postgres`, or `database-sqlite`.

The crate takes `laravel-rust` 0.7. Each crate of an application has to use the same one.

A migration of the application creates Spatie's tables, on each database that holds the tenants' media. With a database for each tenant, that is a tenant migration too.

```rust
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_medialibrary::create_tables(tx).await
}
```

An application that already ran Spatie's migrations calls `add_tenant_columns` in a new migration instead. Its rows then have no tenant, and its files stay at Spatie's paths.

Spatie's provider runs no migration of its own, and the application registers one library, with the tenants:

```rust
providers.add(spatie_medialibrary::service_provider().without_migrations());

let mut library = spatie_medialibrary::MediaLibrary::from_config(services.config());
redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);

services.instance(library);
```

Spatie's temporary uploads take the crate's model: `TemporaryUploads::<TenantTemporaryUpload>::new(library)`, and `uploads::routes::<TenantTemporaryUpload>`.

Spatie queues each conversion in its job `MediaJob`, which a worker runs outside every tenant. Give each conversion a job that carries its tenant, as with Tenantry's `in_tenant`. The library takes the job before `services.instance` registers it:

```rust
use redhaven_tenantry::{TenantId, in_tenant};

#[derive(Queueable)]
struct Convert {
    media_id: i64,
    conversion: Conversion,
    tenant_id: Option<TenantId>,
}

#[job]
impl Convert {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self, library: Inject<MediaLibrary>) -> laravel::Result<()> {
        library.perform_conversion(self.media_id, &self.conversion).await?;
        Ok(())
    }
}

library.conversion_job(|media_id, conversion| Convert {
    media_id,
    conversion,
    tenant_id: redhaven_tenantry::id().ok(),
});
```

`responsive_job` takes the same kind of job, for responsive images. Spatie's job `CleanupMedia`, which deletes a media item's files, needs no tenant: it carries the files' paths, and reads no row.

## Where the work is

- In a tenant: the tenant's media, in the tenant's directory.
- In central: the media of no tenant, the platform's own, at Spatie's paths.
- Without a tenancy package: the media of no tenant. So a program without one works as it does with Spatie alone.
- With a tenancy package, in no tenant and not in central: each read and each write fails with `Error::Outside`. A task from `tokio::spawn` starts there, and so does a queued job on a worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the job its tenant, as with Tenantry's `in_tenant`.
- A tenant's ID has 1 to 63 characters. Any other ID is `Error::InvalidTenant`. It names a directory, so an ID of `.` or `..`, or with `/`, `\`, or a control character, is `Error::UnsafeTenant`.

Each error comes back as the source of Spatie's `Error::Framework`. A media item read in one tenant reaches no row in another: `find`, `save`, and `delete_media` there find the other tenant's own item of that key, or none.

## Limits

- The temporary uploads' query can't return an error. Where the tenant is unknown, the query finds no upload, and each create fails with the crate's error.
- Spatie's `MediaJob` runs outside every tenant, and fails with `Error::Outside`. A conversion needs the application's job, as in Set up. `spatie_s_conversion_job_runs_outside_every_tenant_and_fails` in `with-tenantry/` pins it.
- Spatie's console commands, `media-library:clean`, `media-library:clear`, and `media-library:regenerate`, run in no tenant. With a tenancy package, they fail with `Error::Outside`. Run the work in a command of the application, in each tenant.
- A library of `MediaLibrary::new()` elsewhere, or Spatie's own singleton, has Spatie's repository, which reads every tenant's rows. Register the library of `tenant_library` with `services.instance`, and resolve it.
- Spatie's PHP media model, `use_php_media_model`, keeps Spatie's PHP repository. It holds no tenant.
- The tenant's directory is Tenantry's: `tenants/` and the ID. A tenancy package that deletes another directory leaves the tenant's files.
- On a disk that compares names without case, such as a default macOS volume, `acme` and `Acme` share a directory. Their rows stay apart.
- A file's URL names its tenant's ID, in its path.
- Work that runs during or after its tenant's delete can leave media of the tenant. With one database for all tenants, Tenantry's `run` still runs the work, and it writes a row and a file. With a database for each tenant, an add that started before the drop can write its file after Tenantry deleted the directory. `tests/lifecycle.rs` models both, and `work_as_a_deleted_tenant_writes_its_media_in_one_database_alone` in `with-tenantry/` checks the first.
- An earlier Tenantry's `run` without its provider shows the crate no tenancy package. Then the tenants share the media of no tenant, with no error.

## Upstream limits

What `spatie-laravel-medialibrary` 0.1.13 and `redhaven-tenant-contract` 1 don't expose, and what the crate does in its place. The crate needs no change of Spatie's.

| What isn't exposed | What the crate does, and what it costs |
| --- | --- |
| Spatie's migrations are embedded in its provider, not functions. | The crate copies Spatie's tables in `create_tables`. `tests/tenant_tables.rs` checks that they match Spatie's migrations and `add_tenant_columns`, and a later Spatie release that changes them fails it. |
| `ModelRef`'s stored key and `keys_by_kind` are Spatie's own. | The crate writes the owner's key as JSON, as Spatie does. A later Spatie release that changes the form breaks the reads of an owner's media. |
| `PathGenerator` is synchronous, takes no tenant, and can't return an error. | The generator reads the work's tenant itself. Where it finds none, the path is Spatie's: the repository has refused the work before then. |
| `MediaJob` has no middleware, and `CleanupMedia` has no factory. | A queued conversion loses its tenant, unless the application gives `conversion_job` a job of its own. |
| `TemporaryUploadModel::upload_query` returns a `Builder`, not a `Result`. | A read of the uploads can't fail. Where the tenant is unknown, it finds no upload. |
| The console commands take no tenant, and run outside one. | They can't clean, clear, or regenerate a tenant's media. |
| After a failed add, Spatie deletes the file only when its `find` says the row is gone. | When the find fails, as on a dropped database, the file stays. |
| `redhaven-tenant-contract` names no directory of a tenant. | The crate uses Tenantry's, `tenants/` and the ID. |
| `redhaven-tenant-contract` doesn't say that a tenant was deleted. | Late work writes media of a deleted tenant, as in Limits. |

## License

MIT.
