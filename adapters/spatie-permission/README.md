# redhaven-tenant-spatie-permission

Tenants for [`spatie-laravel-permission`](https://crates.io/crates/spatie-laravel-permission), Spatie's port of laravel-permission to Laravel Rust.

Each tenant has its own roles and permissions. A tenancy package says which tenant the work is for, through [`redhaven-tenant`](https://crates.io/crates/redhaven-tenant), and this crate reads it. The application keeps Spatie's API: its registrar, its checks, its middleware, and its events.

## How a tenant maps onto Spatie's tables

- `roles` and `permissions` have a column `tenant_id`. It holds the tenant's ID, or `''` for a row of no tenant.
- Each unique index of the two tables holds `tenant_id` too. So two tenants can each have a role `admin`.
- `role_has_permissions`, `model_has_roles`, and `model_has_permissions` have no tenant column. Each of their rows names a role or a permission. Spatie reads it only through that role or permission. A foreign key deletes the row with its role or its permission.
- A team is the application's own, inside a tenant. `team_id` keeps Spatie's meaning. A role of no team is the tenant's role in each of its teams, and never another tenant's.
- With a database for each tenant, each database has its own tables, and `tenant_id` holds the tenant's ID there too.

The crate names `roles` and `permissions` to the tenancy package with `tenant_table!`. So the delete of a tenant deletes its roles and permissions, and their foreign keys delete the rest.

## Set up

```toml
[dependencies]
redhaven-tenant-spatie-permission = { version = "0.1", features = ["database-postgres"] }
```

Each feature turns on the driver of the same name in `laravel-rust`: `database-mysql`, `database-postgres`, or `database-sqlite`.

A migration of the application creates Spatie's tables:

```rust
pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_permission::create_tables(tx).await
}
```

An application that already ran Spatie's migration calls `add_tenant_columns` in a new migration instead. Its rows then have no tenant.

The provider names the model: `TenantRole`, or `TenantTeamRole` with teams.

```rust
providers.add(spatie_permission::service_provider::<User, TenantRole>());
```

The work resolves `spatie_permission::Registrar<TenantRole>`, or `TenantRegistrar`, its alias.

## Where the work is

- In a tenant: the tenant's roles and permissions.
- In central: the roles and permissions of no tenant, the platform's own.
- Without a tenancy package: the roles and permissions of no tenant. So a program without one works as it does with Spatie alone.
- With a tenancy package, in no tenant and not in central: a create fails with `Error::Outside`, and a read finds nothing. A task from `tokio::spawn` starts there, and so does a queued job on a worker. Spawn the task with the tenancy package, as with `redhaven_tenantry::spawn`. Give the job its tenant, as with Tenantry's `in_tenant`.
- A tenant's ID has 1 to 63 characters. Any other ID is `Error::InvalidTenant`.
- With the provider of Tenantry 0.12.0 or earlier, a create fails with `Error::OldTenantry`. That Tenantry says nothing through `redhaven-tenant`.

A role or a permission read in one tenant reaches no row in another. Its `grant_key` there is a key that no row has. With a database for each tenant, another tenant's database holds a row of the same key, so this matters.

## Limits

- A read can't return an error. Where a create fails, a read finds no role and no permission. Each check denies, and each assign fails with `RoleDoesNotExist` or `PermissionDoesNotExist`.
- `cached_permission_names` lists the permission names of every tenant. Spatie keeps one cache entry for the whole application. `spatie_s_catalog_of_permission_names_is_one_for_every_tenant` in `tests/tenants.rs` pins it.
- `HasRoles`, `permission_to`, and Spatie's role helpers use `Registrar<Role>`. They don't see `TenantRole`. Use the registrar of `TenantRole` and its `user` in their place.
- Spatie's console commands run in no tenant. With a tenancy package, their creates fail with `Error::Outside`. Run the work in a command of the application, in the tenant.
- `delete_model_assignments` deletes the assignments of a model in each tenant of the database. User IDs that are unique across tenants keep it in one tenant.
- With one database for all tenants, work that runs after its tenant was deleted writes rows of that tenant. Tenantry's `run` still runs the work, and `redhaven-tenant` doesn't say that a tenant is gone. `tests/lifecycle.rs` models it, and `work_as_a_deleted_tenant_writes_its_rows_in_one_database_alone` in `with-tenantry/` checks it. With a database for each tenant, that work fails, because the database is gone.
- An earlier Tenantry's `run` without its provider shows the crate no tenancy package. Then the tenants share the roles of no tenant, with no error.

## Upstream limits

What `spatie-laravel-permission` 0.1.7 doesn't expose, and what that costs.

| Hook that Spatie doesn't expose | What its lack costs |
| --- | --- |
| `GrantModel::query` returns a `Builder`, not a `Result`. | A read can't fail. Where the tenant is unknown, the query matches no row, so a check denies and an assign says the role doesn't exist. |
| The unique indexes are fixed in `migrate_for`. | The crate drops each index and adds it again with `tenant_id`. A later Spatie release that renames an index breaks the migration. |
| `cached_permission_names` has one cache key, `cache_key`, for the application. | The listing holds every tenant's names. No hook makes the key the tenant's. |
| `HasRoles`, `permission_to`, and the role helpers name `Registrar<Role>`, `Role`, and `TeamRole`. | They read the tables without the tenant. The application calls the registrar of `TenantRole` in their place. |
| The console commands take no tenant, and run outside one. | They can't create a tenant's role. |
| `GrantModel::additional_columns` gets a `Blueprint`, with no driver and no transaction. | The tenant column needs a collation of each driver, so the crate adds it in a step of its own after `migrate_for`. |
| The pivot tables have no hook for a column of their own. | The pivots hold no `tenant_id`. They depend on the foreign keys to the roles and permissions, so the delete of a tenant relies on the cascade. |
| No hook runs before a pivot row is written. | The crate can't check that a role and a permission of one assign are of one tenant. `grant_key` stops a model of another tenant instead. |
| `delete_model_assignments` takes no scope. | It deletes a model's assignments in each tenant of the database. |
| `GrantModel` keys are the database's own IDs, with no tenant. | With a database for each tenant, a model read in one tenant has the key of another tenant's row. The crate overrides `grant_key` to return a key no row has. |

Each row is a hook to ask Spatie for, in an issue or a pull request on [spatie/laravel-permission-rust](https://github.com/spatie/laravel-permission-rust).

## License

MIT.
