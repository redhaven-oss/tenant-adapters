# redhaven-tenant-spatie-activitylog

Tenants for [`spatie-laravel-activitylog`](https://crates.io/crates/spatie-laravel-activitylog), Spatie's port of laravel-activitylog to Laravel Rust.

Each tenant has its own activity log. A tenancy package says which tenant the work is for, through [`redhaven-tenant-contract`](https://crates.io/crates/redhaven-tenant-contract), and this crate reads it. The application keeps Spatie's API: its logger, its observers of model events, its options, and its hooks.

## How a tenant maps onto Spatie's table

- `activity_log` has a column `tenant_id`. It holds the tenant's ID, or `''` for an activity of no tenant.
- The table has three indexes that start with `tenant_id`, beside Spatie's own: on the subject, on the causer, and on the time of the activity.
- `TenantActivity` is Spatie's activity with the column, and Spatie's `ActivityRecord`. Its insert writes the work's tenant, and its clean deletes the activities of the work's tenant alone.
- `TenantActivityQuery` reads the work's tenant's activities, with the filters of Spatie's `ActivityQuery`. It returns Spatie's `Activity`.
- With a database for each tenant, each database has its own table, and `tenant_id` holds the tenant's ID there too.

The crate names `activity_log` to the tenancy package with `tenant_table!`. So the delete of a tenant deletes its activities.

## Set up

```toml
[dependencies]
redhaven-tenant-spatie-activitylog = { version = "0.2", features = ["database-postgres"] }
spatie-laravel-activitylog = "0.2"
redhaven-tenantry = "0.17"
```

The crate adapts Spatie's package, so the application adds both. The jobs below use Tenantry. Another tenancy package that speaks `redhaven-tenant-contract` has its own way to run a job in its tenant.

Each feature turns on the driver of the same name in `laravel-rust`: `database-mysql`, `database-postgres`, or `database-sqlite`.

The crate takes `laravel-rust` 0.7. Each crate of an application has to use the same one.

A migration of the application creates Spatie's table, on each database that holds the tenants' activities. With a database for each tenant, that is a tenant migration too.

```rust
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_activitylog::create_tables(tx).await
}
```

An application that already ran Spatie's migration calls `add_tenant_columns` in a new migration instead. Its activities then have no tenant.

Spatie's provider and its observers take the crate's model, and the provider runs no migration of its own:

```rust
use redhaven_tenant_spatie_activitylog::TenantActivity;

providers.add(
    spatie_activitylog::service_provider_with_model::<TenantActivity>().without_migrations(),
);

app.with_events(|events, _| {
    spatie_activitylog::observe_with_model::<Article, TenantActivity>(events);
})
```

The application logs with `ModelActivityLog<TenantActivity>`, and reads with `TenantActivityQuery`:

```rust
let logger = laravel::resolve::<ModelActivityLog<TenantActivity>>().await?;
logger.activity().performed_on(ModelRef::of(&article)).log("published").await?;

let activities = TenantActivityQuery::default().for_model(&article).get(&logger).await?;
```

A job that logs, or that writes a model with an observer, carries its tenant, as with Tenantry's `in_tenant`:

```rust
use redhaven_tenantry::in_tenant;

#[job]
impl Publish {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self, logger: Inject<ModelActivityLog<TenantActivity>>) -> laravel::Result<()> {
        let article = ModelRef::new("article", self.article_id);
        logger.activity().performed_on(article).log("published").await?;
        Ok(())
    }
}
```

## Where the work is

- In a tenant: the tenant's activities.
- In central: the activities of no tenant, the platform's own.
- Without a tenancy package: the activities of no tenant. So a program without one works as it does with Spatie alone.
- With a tenancy package, in no tenant and not in central: each log, read, and clean fails with `Error::Outside`. A task from `tokio::spawn` starts there, and so does a queued job on a worker, and the command `activitylog:clean`. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the job its tenant, as with Tenantry's `in_tenant`.
- A tenant's ID has 1 to 63 characters. Any other ID is `Error::InvalidTenant`.

Each error comes back as Spatie's `Error::Framework`, around a `laravel::Error` that holds it. An activity that names its own `tenant_id` in its extra columns fails with Spatie's `Error::ReservedColumn`.

## Limits

- Spatie's `ModelActivityLog::query` reads its table with no hook. In one database, it reads the activities of each tenant. Read with `TenantActivityQuery`. `spatie_s_own_query_reads_the_activities_of_each_tenant_in_one_database` in `tests/tenants.rs` pins it.
- A model's write whose activity fails, such as outside every tenant, stays when it ran outside a transaction: the framework commits the write before Spatie's observer runs. In a transaction, both roll back.
- Spatie's command `activitylog:clean` runs in no tenant. With a tenancy package, it fails with `Error::Outside`. Clean in a command of the application, in each tenant.
- Spatie's own `ActivityLog`, of its `Activity`, writes activities of no tenant. Resolve `ModelActivityLog<TenantActivity>`.
- A buffered logger writes each activity in the tenant of its flush, not of its log. Flush it in the same tenant. `a_buffered_logger_writes_in_the_tenant_of_its_flush` in `tests/tenants.rs` pins it.
- Work that runs during or after its tenant's delete can leave activities of the tenant. With one database for all tenants, Tenantry's `run` still runs the work, and it writes an activity of the deleted tenant. So does a write whose transaction commits after Tenantry's delete. With a database for each tenant, the dropped database takes the activity with it. `tests/lifecycle.rs` models both, and `work_as_a_deleted_tenant_logs_its_activity_in_one_database_alone` in `with-tenantry/` checks the first.
- An earlier Tenantry's `run` without its provider shows the crate no tenancy package. Then the tenants share the activities of no tenant, with no error.

## Upstream limits

What `spatie-laravel-activitylog` 0.2.6 and `redhaven-tenant-contract` 1 don't expose, and what the crate does in its place. The crate needs no change of Spatie's.

| What isn't exposed | What the crate does, and what it costs |
| --- | --- |
| Spatie's migration is a `db::Migrations` set, `migrations()`, and its step is private. A tenancy package's tenant migrations can't take the set or call the step. | The crate copies Spatie's table in `create_tables`. `tests/tenant_tables.rs` checks that it matches Spatie's migration and `add_tenant_columns`, and a later Spatie release that changes it fails it. |
| `ModelActivityLog::query` reads `db::table` with no hook of the model, and `ActivityQuery`'s filters are Spatie's own. | In one database, Spatie's query reads every tenant's activities. The crate's `TenantActivityQuery` copies its filters. |
| `ActivityDraft::values` is Spatie's own. | The crate's insert adds the tenant to the draft's extra columns, and calls Spatie's insert of `Activity`. |
| The console command takes no tenant, and runs outside one. | It can't clean a tenant's activities. |
| A buffer keeps no tenant with each draft. | A flush writes each activity in the tenant of the flush. |
| `redhaven-tenant-contract` doesn't say that a tenant was deleted. | Late work writes activities of a deleted tenant, as in Limits. |

## License

MIT.
