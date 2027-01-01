# redhaven-tenant-spatie-tags

Tenants for [`spatie-laravel-tags`](https://crates.io/crates/spatie-laravel-tags), Spatie's port of laravel-tags to Laravel Rust.

Each tenant has its own tags. A tenancy package says which tenant the work is for, through [`redhaven-tenant-contract`](https://crates.io/crates/redhaven-tenant-contract), and this crate reads it. The application keeps Spatie's API: its `Tags` of lookups and creates, its slugs, its translations, and its listener of deletes.

## How a tenant maps onto Spatie's tables

- `tags` has a column `tenant_id`. It holds the tenant's ID, or `''` for a tag of no tenant.
- The table has two indexes that start with `tenant_id`: on the type, and on the order.
- `TenantTag` is Spatie's tag with the column, and Spatie's `TagModel`. Its query holds the tags of the work's tenant alone, so each lookup of Spatie's `Tags` of `TenantTag` sees one tenant. Its create writes the work's tenant, and puts a tag with no order after the tenant's last.
- An update or a delete of a tag of another tenant fails with `Error::OtherTenant`, and so does an update that changes `tenant_id`.
- `taggables`, Spatie's table of assignments, has no tenant column. Each row names a tag, and its foreign key deletes the row with its tag. `TenantTaggable` and `TenantTagQuery` read and write only the rows of the tenant's tags.
- With a database for each tenant, each database has its own tables, and `tenant_id` holds the tenant's ID there too.

The crate names `tags` to the tenancy package with `tenant_table!`. So the delete of a tenant deletes its tags, and the foreign key deletes their assignments.

## Set up

```toml
[dependencies]
redhaven-tenant-spatie-tags = { version = "0.2", features = ["database-postgres"] }
spatie-laravel-tags = "0.1"
redhaven-tenantry = "0.17"
```

The crate adapts Spatie's package, so the application adds both. The jobs below use Tenantry. Another tenancy package that speaks `redhaven-tenant-contract` has its own way to run a job in its tenant.

Each feature turns on the driver of the same name in `laravel-rust`: `database-mysql`, `database-postgres`, or `database-sqlite`.

The crate takes `laravel-rust` 0.7. Each crate of an application has to use the same one.

A migration of the application creates Spatie's tables, on each database that holds the tenants' tags. With a database for each tenant, that is a tenant migration too.

```rust
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_tags::create_tables(tx).await
}
```

An application that already ran Spatie's migration calls `add_tenant_columns` in a new migration instead. Its tags then have no tenant.

Each tagged model names the crate's model. Spatie's provider and its `listen` work as they are:

```rust
impl spatie_tags::HasTags for Post {
    type Tag = TenantTag;
}

providers.add(spatie_tags::service_provider());

app.with_events(|events, _| {
    spatie_tags::listen::<Post>(events);
})
```

The application tags with `HasTenantTags::tenant_taggable`, and finds with `TenantTagQuery`:

```rust
use redhaven_tenant_spatie_tags::{HasTenantTags, TenantTag, TenantTagQuery};

let tags = spatie_tags::Tags::for_model::<TenantTag>("en")?;
post.tenant_taggable().attach_names(&tags, &["rust"], None).await?;
let posts = Post::query().with_any_tag_names(&tags, &["rust"], None).get().await?;
```

It lists the types with `TenantTag::types`, and orders the tags with `TenantTag::set_order`.

A job that tags carries its tenant, as with Tenantry's `in_tenant`:

```rust
use redhaven_tenantry::in_tenant;

#[job]
impl TagPost {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self) -> laravel::Result<()> {
        let tags = spatie_tags::Tags::for_model::<TenantTag>("en")?;
        let post = Post::find_or_fail(self.post_id).await?;
        post.tenant_taggable().attach_names(&tags, &["rust"], None).await?;
        Ok(())
    }
}
```

## Where the work is

- In a tenant: the tenant's tags.
- In central: the tags of no tenant, the platform's own.
- Without a tenancy package: the tags of no tenant. So a program without one works as it does with Spatie alone.
- With a tenancy package, in no tenant and not in central: each write and each call of the crate fails with `Error::Outside`. A task from `tokio::spawn` starts there, and so does a queued job on a worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the job its tenant, as with Tenantry's `in_tenant`.
- A tenant's ID has 1 to 63 characters. Any other ID is `Error::InvalidTenant`.

## Limits

- Four of Spatie's calls reach the tags of every tenant, in one database. Use the crate's call in the place of each:
  - Spatie's `Taggable` takes a tag of any tenant, and its sync and detach take the model's tags of each tenant. Use `TenantTaggable`. `spatie_s_taggable_attaches_a_tag_of_another_tenant` in `tests/tenants.rs` pins it.
  - Spatie's `TagQuery` filters by IDs and by types read the assignments of each tenant. Its filters by names are the tenant's. Use `TenantTagQuery`. `spatie_s_filters_by_ids_and_by_types_read_the_assignments_of_each_tenant` pins it.
  - `Tags::types` lists the types of each tenant, and `Tags::set_order` orders a tag of any tenant. Use `TenantTag::types` and `TenantTag::set_order`. `spatie_s_types_and_order_reach_the_tags_of_each_tenant` pins them.
- `TenantTag::query()`, the framework's query of the model, reads every tenant's tags. Read through Spatie's `Tags`, `<TenantTag as TagModel>::query()`, or `TenantTaggable`. `the_query_of_the_tag_model_is_the_tenant_s_and_the_framework_s_is_every_tenant_s` pins it.
- A query of `TagModel` reads the tenant when it is built, not when it runs. Build it in the work's tenant. A query built in one tenant and run in another reads the first tenant's tags.
- A read through `TagModel::query` can't return an error: it returns a query, not a result. So a read where a write fails, such as outside every tenant, finds no tag, with no error.
- Spatie's listener takes each tag of a deleted model, of each tenant. A model of one tenant has the tags of its tenant alone. For a model that several tenants tag, such as a central model, take its tags in each tenant with `TenantTaggable::detach_all`.
- Work that runs during or after its tenant's delete can leave tags of the tenant. With one database for all tenants, Tenantry's `run` still runs the work, and it creates a tag of the deleted tenant. So does a create whose transaction commits after Tenantry's delete, with its assignments. With a database for each tenant, the dropped database takes the tag with it. `tests/lifecycle.rs` models both, and `work_as_a_deleted_tenant_creates_its_tag_in_one_database_alone` in `with-tenantry/` checks the first.
- An earlier Tenantry's `run` without its provider shows the crate no tenancy package. Then the tenants share the tags of no tenant, with no error.

## Upstream limits

What `spatie-laravel-tags` 0.1.6 and `redhaven-tenant-contract` 1 don't expose, and what the crate does in its place. The crate needs no change of Spatie's.

| What isn't exposed | What the crate does, and what it costs |
| --- | --- |
| `Taggable` writes `taggables` through the table, and checks the tags' keys with no hook of the `TagModel`. | `TenantTaggable` has each of its calls, and reads and writes the rows of the tenant's tags alone. Spatie's `Taggable` stays as it is. |
| `TagQuery`'s filters by IDs and by types read `taggables` with no hook. | `TenantTagQuery` has each of its filters. Its filters by names call Spatie's. |
| `Tags::types` and `Tags::set_order` read and write the table with no hook. | `TenantTag::types` and `TenantTag::set_order` do the same in the tenant. |
| Spatie's hook of a create orders a tag after the last of the table. | The crate's hook orders it after the tenant's last, then calls Spatie's. |
| `TagModel::query` returns a query, not a result. | A read where the tenant is unknown finds no tag, as in Limits. |
| `redhaven-tenant-contract` doesn't say that a tenant was deleted. | Late work writes tags of a deleted tenant, as in Limits. |

## License

MIT.
