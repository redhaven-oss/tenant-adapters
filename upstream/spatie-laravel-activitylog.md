# Requests to spatie/laravel-activitylog-rust

Checked against `spatie-laravel-activitylog` 0.2.6. Each section below is one issue: its heading is the title, and the rest is the body.

The adapter is `redhaven-tenant-spatie-activitylog`. It holds each tenant's activities in the same table, with a `tenant_id` column, through its own `ActivityRecord`. It reads the tenant from `redhaven-tenant`, and changes no code of the package.

## 1. Expose the migration as a function

Gap: AL-1.

**What happens now.** `migrations()`, in `src/activity.rs`, returns the migration of `activity_log` as a `db::Migrations` set. Its step, `migrate` of `database/migrations/2026_11_30_000000_create_activity_log.rs`, is private.

**What it costs.** A tenancy package runs each tenant's migrations itself. Tenantry's `TenantMigrations` can't take a `db::Migrations` set, and the step can't be called. So the adapter copies the table, and a test checks the copy against Spatie's migration. A release that changes the table fails that test, and needs a new release of the adapter.

**The hook.** The step as a public function, which the embedded migration calls:

```rust
pub async fn create_activity_log_table(tx: &mut Transaction<'_>) -> laravel::Result<()>;
```

**What the adapter does with it.** `create_tables` calls it, then adds the tenant column. The copy and its test go.

## 2. Let the model give the query of its activities

Gap: AL-2.

**What happens now.** `ModelActivityLog::query`, in `src/logger.rs`, reads `db::table(config.table_name)` with the filters of `ActivityQuery`. No hook of `ActivityRecord` runs. `ActivityQuery`'s filters are private.

**What it costs.** In one database, `query` reads every tenant's activities. A tenant's page that lists its activities shows another tenant's. The adapter has `TenantActivityQuery`, a copy of the filters, and the application must call it in place of `query`.

**The hook.** A query of the model, whose default is the current table:

```rust
pub trait ActivityRecord: Model<Key = i64> {
    fn activities(config: &Config) -> Result<db::Builder> {
        let mut query = db::table(config.table_name.clone());
        if let Some(connection) = &config.database_connection {
            query = query.connection(connection.clone());
        }
        Ok(query)
    }
}
```

`ModelActivityLog::query` and the default `clean_activities` start from it.

**What the adapter does with it.** `TenantActivity::activities` filters by the work's tenant, and returns the adapter's error outside one. `TenantActivityQuery` goes. The test that pins Spatie's query then asserts that each tenant reads its own activities.

## 3. Let the model change a draft when it is logged

Gap: AL-4.

**What happens now.** With `buffer.enabled`, the logger keeps each draft until `flush`, in `src/logger.rs`. The draft reaches `ActivityRecord::insert_activity` at the flush. `before_logging` runs at the log, but it is a hook of one logger, and the provider binds a new logger at each resolve.

**What it costs.** The adapter reads the tenant in `insert_activity`, so a buffered activity is written in the tenant of the flush, not the tenant that logged it.

**The hook.** A hook of the model that runs at the log, before the draft is buffered or inserted:

```rust
pub trait ActivityRecord: Model<Key = i64> {
    fn prepare_activity(config: &Config, activity: &mut ActivityDraft) -> Result<()> {
        let _ = (config, activity);
        Ok(())
    }
}
```

**What the adapter does with it.** `prepare_activity` puts the work's tenant in the draft's `extra`, and `insert_activity` writes it. The test that pins the flush's tenant then asserts the tenant of the log.

## 4. Make `ActivityDraft::values` public

Gap: none of the roadmap. A row of the Upstream limits table.

**What happens now.** `ActivityDraft::values`, in `src/activity.rs`, is `pub(crate)`. It turns a draft into the values of a row.

**What it costs.** An `ActivityRecord` with a column of its own can't build the row of a draft. The adapter puts its column in the draft's `extra`, then calls `Activity`'s `insert_activity`. That works, but it ties the adapter to the insert of `Activity`, and to the table and connection of the config.

**The hook.** `ActivityDraft::values` becomes public.

**What the adapter does with it.** Its `insert_activity` builds the values, adds its column, and inserts them itself.
