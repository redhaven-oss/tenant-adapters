# Roadmap: the adapters

This file records the gaps of each adapter. For each gap, it says what the adapter does, what stays the application's job, and why. A gap of an adapted package goes in the adapter's README too, under "Upstream limits".

An adapter makes one package tenant-aware through `redhaven-tenant`, and holds tenant rows as Sourcery does: a `tenant_id` column in each table of tenant rows, read from `redhaven_tenant::current()`, and each such table named with `tenant_table!`. It changes no code of the package. So each gap is a hook that the package or the tenancy package doesn't have yet.

## The adapters

| Adapter | Package | State |
| --- | --- | --- |
| `redhaven-tenant-spatie-permission` | `spatie-laravel-permission` 0.1.7 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-medialibrary` | Spatie's media library port | Planned, in a pull request of its own. |
| `redhaven-tenant-spatie-activitylog` | Spatie's activity log port | Planned, in a pull request of its own. |

## The gaps

| Gap | What it costs | The adapter's part |
| --- | --- | --- |
| SP-1 | `GrantModel::query` can't return an error. | Stays: a read where the tenant is unknown finds nothing. |
| SP-2 | Spatie's unique indexes have no `tenant_id`. | Done: the adapter builds them again with it. |
| SP-3 | `cached_permission_names` lists every tenant's names. | Open: pinned by a test, and in `OPEN` of the oracle. |
| SP-4 | `HasRoles` and the role helpers name Spatie's own `Role`. | Stays: the application calls the registrar of `TenantRole`. |
| SP-5 | Spatie's console commands run in no tenant. | Stays: their creates fail with `Error::Outside`. |
| SP-6 | The keys of Spatie's models are per database. | Done: `grant_key` is a key no row has in another tenant. |
| SP-7 | The pivots have no tenant column. | Done: their foreign keys cascade from the roles and permissions. |
| SP-8 | `delete_model_assignments` deletes in each tenant. | Stays: user IDs that are unique across tenants. |
| RT-1 | Work after its tenant's delete still runs, in one database. | Open: in `redhaven-tenant` and Tenantry. |

### SP-1: a read can't fail

Stays, until Spatie's query can return an error.

- **Before.** Spatie alone reads each role of the table. No tenant exists for it.
- **Why the adapter can't return an error.** `GrantModel::query` returns a `Builder<Self>`, not a `Result`. It is Spatie's one way in to each read.
- **What the adapter has now.** Where a create fails, such as outside a tenant with a tenancy package, the query matches no row: the key in an empty set. So it fails closed. Each check denies, and each assign fails with `RoleDoesNotExist` or `PermissionDoesNotExist`. The create returns the adapter's `Error`, which names the fix.
- **Stays.** The read gives Spatie's error, not the adapter's. The README's "Limits" says so.
- **Done when.** Spatie's `GrantModel::query` returns a `Result<Builder<Self>>`, and a read outside a tenant returns `Error::Outside`. `tests/tenants.rs` checks it.

### SP-2: the unique indexes name no tenant

Done.

- **Before.** `migrate_for` adds unique indexes on `(name, guard_name)`, and on `(team_id, name, guard_name)` with teams. So two tenants in one database couldn't each have a role `admin`.
- **Why the adapter can't change them in place.** `migrate_for` builds the indexes, and has no hook for their columns.
- **What the adapter has now.** `create_tables` and `add_tenant_columns` drop each index and add it again with `tenant_id`. `tests/tenant_tables.rs` reads the indexes of the schema, with and without teams.
- **Stays.** A later Spatie release that renames an index breaks the step. `scripts/canary` doesn't cover Spatie, so the adapter pins `0.1.7` and a new release is a change of this repository.
- **Done when.** Spatie gives a hook for the columns of its unique indexes, and the adapter drops no index.

### SP-3: the catalog of permission names spans tenants

Open.

- **Before.** `cached_permission_names` keeps one cache entry, under `cache_key`, for the application.
- **Why the adapter can't fix it.** The key is in Spatie's config. No hook makes it the tenant's, and the registrar reads it once.
- **What the adapter has now.** Nothing. `spatie_s_catalog_of_permission_names_is_one_for_every_tenant` in `tests/tenants.rs` pins it. `Finding::Catalog` is in `OPEN` of the oracle.
- **Stays.** The application doesn't show the listing to a tenant.
- **Done when.** Spatie takes the cache key from a hook, the test asserts that each tenant has its own names, and `OPEN` is empty.

### SP-4: Spatie's helpers name its own models

Stays, until Spatie's helpers take the role model.

- **Before.** `HasRoles`, `permission_to`, and the role helpers resolve `Registrar<Role>`, and read `Role` or `TeamRole`.
- **Why the adapter can't reach them.** The models are named in Spatie's code, not taken as a type parameter.
- **What the adapter has now.** `TenantRegistrar`, `Registrar<TenantRole>`, and its `user`, which give the same calls.
- **Done when.** Spatie's helpers take the role model, and a test of `tests/tenants.rs` calls them in a tenant.

### SP-5: the console commands run in no tenant

Stays.

- **Before.** `permission:create-role` and the other commands write rows of no tenant.
- **Why.** The commands take no tenant, and a tenancy package doesn't run them in one.
- **What the adapter has now.** With a tenancy package, their creates fail with `Error::Outside`. Without one, they write rows of no tenant, as Spatie alone does.
- **Done when.** Spatie's commands, or the tenancy package, take a tenant, and the command writes the tenant's role.

### SP-6: a model of one tenant reaches a row of another

Done. The oracle found it.

- **Before.** With a database for each tenant, a role read in tenant A had the key of a row in tenant B's database. In B's work, `role(&r)` and `delete_role` of A's model reached B's row.
- **Why the query isn't enough.** Spatie reloads, assigns, and deletes by `grant_key`, and the key is a database's own ID, with no tenant. Some of those statements go to the pivots, past `query()`.
- **What the adapter has now.** Each model overrides `grant_key`. In the work of another tenant, it is `i64::MIN`, a key no row has. `a_role_that_one_tenant_read_has_no_key_in_another` in `tests/tenants.rs` and `a_role_that_one_tenant_read_reaches_no_role_of_another` in `with-tenantry/` check it. The second fails without the override.
- **Done when.** It is done.

### SP-7: the pivots have no tenant column

Done.

- **Before.** `role_has_permissions`, `model_has_roles`, and `model_has_permissions` hold the keys of a role, a permission, and a model.
- **Why the adapter adds no column.** Spatie has no hook for a pivot's columns, or before a pivot row is written.
- **What the adapter has now.** Spatie reads a pivot row only through its role or its permission, which the query holds to the tenant. A foreign key deletes the row with its role or its permission, on each database, SQLite too. `tests/tenant_tables.rs` checks the keys, and `tests/tenants.rs` checks the delete.
- **Stays.** The delete of a tenant relies on the cascade.

### SP-8: `delete_model_assignments` deletes in each tenant

Stays.

- **Before.** It deletes the assignments of a model by its type and its ID, with no scope.
- **What the adapter has now.** Nothing. With user IDs that are unique across tenants, it deletes one tenant's assignments.
- **Done when.** Spatie's call takes the role model's query, and a test of `tests/tenants.rs` keeps the other tenant's assignments.

### RT-1: work after its tenant's delete

Open, in `redhaven-tenant` and Tenantry.

- **Before.** In one database, `redhaven_tenantry::run` with a deleted tenant's ID still runs the work. So a late job writes a role of the deleted tenant, and no delete removes it.
- **Why the adapter can't stop it.** `redhaven-tenant` says which tenant the work is for, not whether it exists.
- **What the adapter has now.** `tests/lifecycle.rs` models it: in one database, a create during the delete leaves a row. `work_as_a_deleted_tenant_writes_its_rows_in_one_database_alone` in `with-tenantry/` checks it. With a database for each tenant, the work fails, because the database's connection is gone.
- **Done when.** Tenantry's `run` refuses a deleted tenant, or `redhaven-tenant` says that a tenant is gone, and the model's fault in one database is gone.
