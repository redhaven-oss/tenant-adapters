# redhaven-tenant-spatie-webhook-client

Tenants for [`spatie-laravel-webhook-client`](https://crates.io/crates/spatie-laravel-webhook-client), Spatie's port of laravel-webhook-client to Laravel Rust.

Each tenant has its own webhook calls. A tenancy package says which tenant the work is for, through [`redhaven-tenant-contract`](https://crates.io/crates/redhaven-tenant-contract), and this crate reads it. The application keeps Spatie's API: its `WebhookProcessor`, its validators, profiles, and responses, and its `QueuedJob`.

## How a tenant maps onto Spatie's table

- `webhook_calls` has a column `tenant_id`. It holds the tenant's ID, or `''` for a call of no tenant.
- The table has two indexes that start with `tenant_id`: on the endpoint's name, and on the time of the call.
- `TenantWebhookCallModel` is Spatie's `WebhookCallModel`, in the place of its `DatabaseWebhookCallModel`. Its store writes the call and its tenant in one transaction. The lookup of a profile reads the tenant's calls alone.
- `TenantWebhookCall` is the call that Spatie's processor gives the job: Spatie's `WebhookCall`, and the ID of its tenant. `TenantWebhookCall::find` and `TenantWebhookCall::prune` read and delete the tenant's calls alone.
- The save of a job's error on a call of another tenant fails with `Error::OtherTenant`.
- With a database for each tenant, each database has its own table, and `tenant_id` holds the tenant's ID there too.

The crate names `webhook_calls` to the tenancy package with `tenant_table!`. So the delete of a tenant deletes its calls.

## Set up

```toml
[dependencies]
redhaven-tenant-spatie-webhook-client = { version = "0.2", features = ["database-postgres"] }
spatie-laravel-webhook-client = "0.1"
redhaven-tenantry = "0.17"
```

The crate adapts Spatie's package, so the application adds both. The jobs below use Tenantry. Another tenancy package that speaks `redhaven-tenant-contract` has its own way to run a job in its tenant.

Each feature turns on the driver of the same name in `laravel-rust`: `database-mysql`, `database-postgres`, or `database-sqlite`.

The crate takes `laravel-rust` 0.7. Each crate of an application has to use the same one.

A migration of the application creates Spatie's table, on each database that holds the tenants' calls. With a database for each tenant, that is a tenant migration too. Register Spatie's provider without its migration:

```rust
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_webhook_client::create_tables(tx).await
}

providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
```

An application that already ran Spatie's migration calls `add_tenant_columns` in a new migration instead. Its calls then have no tenant.

The processor takes the crate's model. The job carries the call's ID and its tenant, and finds the call again in its tenant, as with Tenantry's `in_tenant`:

```rust
use redhaven_tenant_spatie_webhook_client::{TenantWebhookCall, TenantWebhookCallModel};
use redhaven_tenantry::{TenantId, in_tenant};
use spatie_laravel_webhook_client::{Error, QueuedJob, WebhookProcessor};

#[derive(Queueable)]
pub struct ProcessPayment {
    pub call_id: i64,
    pub tenant_id: Option<TenantId>,
}

#[job]
impl ProcessPayment {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        if let Some(call) = TenantWebhookCall::find(self.call_id).await? {
            record_payment(&call.call.payload).await?;
        }
        Ok(())
    }
}

pub async fn receive(request: Request) -> Result<Response, Error> {
    let job = QueuedJob::new(|call: TenantWebhookCall| ProcessPayment {
        call_id: call.call.id,
        tenant_id: call.tenant_id.parse().ok(),
    });
    WebhookProcessor::new(config(), TenantWebhookCallModel, job)
        .process(request)
        .await
}
```

The route of the webhook is a route of the tenant's domain, or of central's. A scheduled task of the application prunes the old calls of each tenant with `TenantWebhookCall::prune`.

## Where the work is

- In a tenant: the tenant's calls.
- In central: the calls of no tenant, the platform's own.
- Without a tenancy package: the calls of no tenant. So a program without one works as it does with Spatie alone.
- With a tenancy package, in no tenant and not in central: each call of the crate fails with `Error::Outside`, and the processor stores no call. A task from `tokio::spawn` starts there, and so does a queued job on a worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the job its tenant, as with Tenantry's `in_tenant`.
- A tenant's ID has 1 to 63 characters. Any other ID is `Error::InvalidTenant`.
- The model's errors reach Spatie's processor as its `Error::Framework`, which holds the crate's `Error`.

## Limits

- Spatie's `DatabaseWebhookCallModel` stores calls of no tenant, and its lookup reads every tenant's calls, in one database. Give the processor `TenantWebhookCallModel`. `spatie_s_model_stores_calls_of_no_tenant` in `tests/tenants.rs` pins it.
- Spatie's `WebhookCall::find` finds the call of any tenant, and `WebhookCall::prune` deletes the old calls of each tenant, in one database. Use `TenantWebhookCall::find` and `TenantWebhookCall::prune`. `spatie_s_find_finds_the_call_of_any_tenant` and `spatie_s_prune_deletes_the_old_calls_of_each_tenant` pin them.
- Spatie's command `webhook-client:prune` runs in no tenant, with Spatie's prune. In one database, it prunes the old calls of each tenant. With a database for each tenant, it prunes central's alone. `spatie_s_prune_command_prunes_the_database_of_central_and_the_crate_s_each_tenant` in `with-tenantry/` checks both.
- Spatie's `QueuedJob` carries no tenant. Its factory, the application's own, gives the job the call's tenant. A job without one runs outside every tenant, and fails with `Error::Outside` at its first call of the crate. The queue `sync` runs the job at once, in the scope of the request. With a database for each tenant, Tenantry 0.13 refuses such a job's find of the call with `LostTenantDatabase`. `a_job_without_its_tenant_on_the_queue_sync_finds_its_call_only_in_one_database` in `with-tenantry/` checks both modes.
- A call whose `tenant_id` names the work's tenant, and whose ID is a call of another tenant, saves no error: the save changes the rows of the work's tenant alone. Read the call with `TenantWebhookCall::find` in its tenant.
- Work that runs during or after its tenant's delete can leave calls of the tenant. With one database for all tenants, Tenantry's `run` still runs the work, and it stores a call of the deleted tenant. So does a store whose transaction commits after Tenantry's delete. With a database for each tenant, the dropped database takes the call with it. `tests/lifecycle.rs` models both, and `work_as_a_deleted_tenant_stores_its_call_in_one_database_alone` in `with-tenantry/` checks the first.
- An earlier Tenantry's `run` without its provider shows the crate no tenancy package. Then the tenants share the calls of no tenant, with no error.

## Upstream limits

What `spatie-laravel-webhook-client` 0.1.9 and `redhaven-tenant-contract` 1 don't expose, and what the crate does in its place. The crate needs no change of Spatie's.

| What isn't exposed | What the crate does, and what it costs |
| --- | --- |
| Spatie's migration is a set of the framework's, not a function. | `create_tables` creates the same table, with the tenant column. `tests/tenant_tables.rs` checks the copy. |
| `WebhookCall::find` and `WebhookCall::prune` read and delete the table with no hook. | `TenantWebhookCall::find` and `TenantWebhookCall::prune` do the same in the tenant. Spatie's stay as they are. |
| `webhook-client:prune` runs in no tenant. | The application prunes in each tenant, as in Limits. |
| `QueuedJob` carries no tenant. | The application's factory carries it, as in Set up. |
| `redhaven-tenant-contract` doesn't say that a tenant was deleted. | Late work stores calls of a deleted tenant, as in Limits. |

## License

MIT.
