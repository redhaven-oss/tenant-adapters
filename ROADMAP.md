# Roadmap: the adapters

This file records the gaps of each adapter. For each gap, it says what the adapter does, what stays the application's job, and why. A gap of an adapted package goes in the adapter's README too, under "Upstream limits". `upstream/` holds a draft of each request to the package.

An adapter makes one package tenant-aware through `redhaven-tenant`, and holds tenant rows as Sourcery does: a `tenant_id` column in each table of tenant rows, read from `redhaven_tenant::current()`, and each such table named with `tenant_table!`. It changes no code of the package. So each gap is a hook that the package or the tenancy package doesn't have yet.

## The adapters

| Adapter | Package | State |
| --- | --- | --- |
| `redhaven-tenant-spatie-permission` | `spatie-laravel-permission` 0.1.7 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-medialibrary` | `spatie-laravel-medialibrary` 0.1.13 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-activitylog` | `spatie-laravel-activitylog` 0.2.6 | 0.1.0, in this repository. |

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
| ML-1 | Spatie's migrations aren't functions. | Done: the adapter copies them, and a test checks the copy. |
| ML-2 | Spatie's `MediaJob` carries no tenant. | Stays: the application's `conversion_job` carries it. |
| ML-3 | The temporary uploads' query can't return an error. | Stays: a read where the tenant is unknown finds nothing. |
| ML-4 | Spatie's console commands run in no tenant. | Stays: they fail with `Error::Outside`. |
| ML-5 | `redhaven-tenant` names no directory of a tenant. | Stays: the adapter uses Tenantry's, `tenants/<id>`. |
| ML-6 | A failed add keeps its file when Spatie can't read the row. | Open: in Spatie. |
| AL-1 | Spatie's migration is a set, not a function. | Done: the adapter copies it, and a test checks the copy. |
| AL-2 | Spatie's `ModelActivityLog::query` has no hook. | Stays: the application reads with `TenantActivityQuery`. |
| AL-3 | Spatie's command `activitylog:clean` runs in no tenant. | Stays: it fails with `Error::Outside`. |
| AL-4 | A buffer keeps no tenant with each activity. | Stays: a flush writes in the tenant of the flush. |
| RT-1 | Work after its tenant's delete still runs. | Open: in `redhaven-tenant` and Tenantry. |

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

- **Before.** In one database, `redhaven_tenantry::run` with a deleted tenant's ID still runs the work. So a late job writes a role, a media item, or an activity of the deleted tenant, and no delete removes it.
- **Why the adapter can't stop it.** `redhaven-tenant` says which tenant the work is for, not whether it exists.
- **What the adapter has now.** Each adapter's `tests/lifecycle.rs` models it: in one database, a create during the delete leaves a row, and the media library's add leaves its file too. `work_as_a_deleted_tenant_writes_its_rows_in_one_database_alone`, `work_as_a_deleted_tenant_writes_its_media_in_one_database_alone`, and `work_as_a_deleted_tenant_logs_its_activity_in_one_database_alone` in `with-tenantry/` check it. With a database for each tenant, the work fails, because the database's connection is gone.
- **Done when.** Tenantry's `run` refuses a deleted tenant, or `redhaven-tenant` says that a tenant is gone, and the model's fault in one database is gone.

### ML-1: Spatie's migrations aren't functions

Done, until Spatie exposes its migrations.

- **Before.** Spatie's provider runs its two migrations, which it embeds. A tenancy package's tenant migrations can't call them.
- **What the adapter has now.** `create_tables` creates the same tables, then adds the tenant columns. The application registers Spatie's provider with `without_migrations()`. `tests/tenant_tables.rs` checks that `create_tables` makes the tables of Spatie's migrations and `add_tenant_columns`.
- **Stays.** A later Spatie release that changes its tables fails the test, and needs a new function of the adapter.
- **Done when.** Spatie gives its migrations as functions, and `create_tables` calls them.

### ML-2: Spatie's `MediaJob` carries no tenant

Stays, until Spatie's job takes middleware.

- **Before.** Spatie queues each conversion and each set of responsive images in `MediaJob`, which a worker runs outside every tenant.
- **Why the adapter can't reach it.** The job is Spatie's own, with no middleware, and the adapter can't name Tenantry's `in_tenant`.
- **What the adapter has now.** `MediaJob` fails with `Error::Outside`, and retries. The README shows a job of the application for `conversion_job`, which carries the tenant. `the_application_s_conversion_job_runs_in_its_tenant` and `spatie_s_conversion_job_runs_outside_every_tenant_and_fails` in `with-tenantry/` check both. `CleanupMedia` needs no tenant: it deletes paths, and reads no row.
- **Done when.** Spatie's job takes the application's middleware, or `redhaven-tenant` carries a tenant through a queue.

### ML-3: the temporary uploads' query can't fail

Stays, until Spatie's query can return an error.

- **Before.** `TemporaryUploadModel::upload_query` returns a `Builder<Self>`.
- **What the adapter has now.** Where the tenant is unknown, the query matches no row. Each create fails in the model's `creating` hook, with the adapter's error.
- **Done when.** Spatie's query returns a `Result`, and a read outside a tenant returns `Error::Outside`.

### ML-4: the console commands run in no tenant

Stays.

- **Before.** `media-library:clean`, `media-library:clear`, and `media-library:regenerate` page through each media item.
- **What the adapter has now.** With a tenancy package, they fail with `Error::Outside`. Without one, they work on the media of no tenant, as Spatie alone does.
- **Done when.** Spatie's commands, or the tenancy package, take a tenant.

### ML-5: a tenant's directory is Tenantry's

Stays, until `redhaven-tenant` names a tenant's directory.

- **Before.** Spatie puts each file at `<id>/<uuid>/<name>` on its disk.
- **What the adapter has now.** `TenantPathGenerator` puts a tenant's files under `tenants/<tenant>`, the directory that Tenantry's `tenants::delete` deletes from each disk. A tenant's ID that names no single directory is `Error::UnsafeTenant`. `the_delete_of_a_tenant_deletes_its_media_and_its_files` in `with-tenantry/` checks the delete.
- **Stays.** Another tenancy package deletes another directory, or none.
- **Done when.** `redhaven-tenant` names the directory of a tenant, and the adapter reads it.

### ML-6: a failed add keeps its file

Open, in Spatie.

- **Before.** Spatie writes a file inside the transaction of its add. When the add fails, it deletes the file if its `find` says the row is gone.
- **Why the adapter can't fix it.** When the find itself fails, as on a tenant's dropped database, Spatie keeps the file. A disk has no transaction.
- **What the adapter has now.** `tests/lifecycle.rs` models it: with a database for each tenant, an add during the delete can leave a file of the deleted tenant.
- **Done when.** Spatie deletes the file of a failed add whatever its find returns, and the model's fault with a database for each tenant is gone.

### AL-1: Spatie's migration is a set, not a function

Done, until Spatie exposes its migration.

- **Before.** Spatie's provider runs its migration of `activity_log`. `migrations()` gives it as a `db::Migrations` set, whose step is private. A tenancy package's tenant migrations, such as Tenantry's `TenantMigrations`, can't take the set or call the step.
- **What the adapter has now.** `create_tables` creates the same table, then adds the tenant column. The application registers Spatie's provider with `without_migrations()`. `tests/tenant_tables.rs` checks that `create_tables` makes the table of Spatie's migration and `add_tenant_columns`.
- **Stays.** A later Spatie release that changes its table fails the test, and needs a new function of the adapter.
- **Done when.** Spatie gives its migration as a function, and `create_tables` calls it.

### AL-2: Spatie's query reads every tenant's activities

Stays, until Spatie's query takes a hook of the model.

- **Before.** `ModelActivityLog::query` reads `db::table` of the logger's table, with the filters of `ActivityQuery`.
- **Why the adapter can't reach it.** The query has no hook of the `ActivityRecord`, and `ActivityQuery`'s filters are Spatie's own.
- **What the adapter has now.** `TenantActivityQuery` has the same filters, and reads the activities of the work's tenant alone. With a database for each tenant, Spatie's query reads the tenant's database, so it holds there. In one database, it reads each tenant's activities: `spatie_s_own_query_reads_the_activities_of_each_tenant_in_one_database` in `tests/tenants.rs` pins it, and `Finding::SpatieQuery` is in `OPEN` of the oracle.
- **Done when.** Spatie's query reads through a hook of the model, the test asserts that each tenant reads its own activities, and `OPEN` is empty.

### AL-3: the console command runs in no tenant

Stays.

- **Before.** `activitylog:clean` deletes the old activities of the table.
- **What the adapter has now.** `TenantActivity::clean_activities` deletes the activities of the work's tenant alone. With a tenancy package, the command fails with `Error::Outside`: `the_command_that_cleans_the_log_runs_outside_every_tenant_and_is_refused` in `with-tenantry/` checks it. Without one, it cleans the activities of no tenant, as Spatie alone does.
- **Done when.** Spatie's command, or the tenancy package, takes a tenant.

### AL-4: a buffer keeps no tenant

Stays, until Spatie's buffer keeps a hook's data with each draft.

- **Before.** A logger with `buffer.enabled` keeps each draft until `flush`, which inserts each one.
- **Why the adapter can't reach it.** The insert of `ActivityRecord` runs at the flush, and the draft holds no tenant.
- **What the adapter has now.** A flush writes each activity in the tenant of the flush. `a_buffered_logger_writes_in_the_tenant_of_its_flush` in `tests/tenants.rs` pins it. Spatie's provider refuses a buffer with its observers, so only a logger that the application owns buffers.
- **Done when.** The draft keeps the tenant of its log, and the flush writes it there.
