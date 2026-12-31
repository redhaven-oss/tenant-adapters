# Roadmap: the adapters

This file records the gaps of each adapter. For each gap, it says what the adapter does, what stays the application's job, and why. A gap of an adapted package goes in the adapter's README too, under "Upstream limits".

An adapter makes one package tenant-aware through `redhaven-tenant-contract`, and holds tenant rows as Sourcery does: a `tenant_id` column in each table of tenant rows, read from `redhaven_tenant_contract::current()`, and each such table named with `tenant_table!`. It changes no code of the package, and needs no change of it. So each gap is a hook that the package doesn't have. The adapter does that work itself, or the gap stays: a limit of the README, with what the application does about it. Only `redhaven-tenant-contract` and Tenantry, this organization's own packages, close a gap from outside the adapter.

## The adapters

| Adapter | Package | State |
| --- | --- | --- |
| `redhaven-tenant-spatie-permission` | `spatie-laravel-permission` 0.1.7 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-medialibrary` | `spatie-laravel-medialibrary` 0.1.13 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-activitylog` | `spatie-laravel-activitylog` 0.2.6 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-tags` | `spatie-laravel-tags` 0.1.6 | 0.1.0, in this repository. |
| `redhaven-tenant-spatie-webhook-client` | `spatie-laravel-webhook-client` 0.1.9 | 0.1.0, in this repository. |

## The gaps

| Gap | What it costs | The adapter's part |
| --- | --- | --- |
| SP-1 | `GrantModel::query` can't return an error. | Stays: a read where the tenant is unknown finds nothing. |
| SP-2 | Spatie's unique indexes have no `tenant_id`. | Done: the adapter builds them again with it. |
| SP-3 | `cached_permission_names` lists every tenant's names. | Done: `TenantPermission::names` reads the tenant's own. |
| SP-4 | `HasRoles` and the role helpers name Spatie's own `Role`. | Done: `HasTenantRoles`, and the helpers of the adapter's roles. |
| SP-5 | Spatie's console commands run in no tenant. | Stays: their creates fail with `Error::Outside`. |
| SP-6 | The keys of Spatie's models are per database. | Done: `grant_key` is a key no row has in another tenant. |
| SP-7 | The pivots have no tenant column. | Done: their foreign keys cascade from the roles and permissions. |
| SP-8 | `delete_model_assignments` deletes in each tenant. | Done: the adapter's `delete_model_assignments` deletes in the tenant. |
| ML-1 | Spatie's migrations aren't functions. | Done: the adapter copies them, and a test checks the copy. |
| ML-2 | Spatie's `MediaJob` carries no tenant. | Stays: the application's `conversion_job` carries it. |
| ML-3 | The temporary uploads' query can't return an error. | Stays: a read where the tenant is unknown finds nothing. |
| ML-4 | Spatie's console commands run in no tenant. | Stays: they fail with `Error::Outside`. |
| ML-5 | `redhaven-tenant-contract` names no directory of a tenant. | Stays: the adapter uses Tenantry's, `tenants/<id>`. |
| ML-6 | A failed add keeps its file when Spatie can't read the row. | Stays: an add during the delete can leave its file. |
| AL-1 | Spatie's migration is a set, not a function. | Done: the adapter copies it, and a test checks the copy. |
| AL-2 | Spatie's `ModelActivityLog::query` has no hook. | Done: `TenantActivityQuery` reads the tenant's own. |
| AL-3 | Spatie's command `activitylog:clean` runs in no tenant. | Stays: it fails with `Error::Outside`. |
| AL-4 | A buffer keeps no tenant with each activity. | Stays: a flush writes in the tenant of the flush. |
| TG-1 | Spatie's `Taggable` has no hook of the tag model. | Done: `TenantTaggable` writes the tenant's own. |
| TG-2 | `TagQuery`'s filters by IDs and by types have no hook. | Done: `TenantTagQuery` reads the tenant's own. |
| TG-3 | `Tags::types` and `Tags::set_order` have no hook. | Done: `TenantTag::types` and `TenantTag::set_order`. |
| TG-4 | Spatie orders a new tag after the table's last. | Done: the adapter orders it after the tenant's last. |
| TG-5 | `TagModel::query` can't return an error. | Stays: a read where the tenant is unknown finds nothing. |
| TG-6 | Spatie's listener of deletes has no hook. | Stays: it takes a deleted model's tags of each tenant. |
| WC-1 | Spatie's migration is a set, not a function. | Done: the adapter copies it, and a test checks the copy. |
| WC-2 | `WebhookCall::find` and `WebhookCall::prune` have no hook. | Done: `TenantWebhookCall::find` and `prune` read the tenant's own. |
| WC-3 | Spatie's command `webhook-client:prune` runs in no tenant. | Stays: the application prunes in each tenant. |
| WC-4 | Spatie's `QueuedJob` carries no tenant. | Stays: the application's factory carries it. |
| RT-1 | Work after its tenant's delete still runs. | Open: in `redhaven-tenant-contract` and Tenantry. |

### SP-1: a read can't fail

Stays.

- **Before.** Spatie alone reads each role of the table. No tenant exists for it.
- **Why the adapter can't return an error.** `GrantModel::query` returns a `Builder<Self>`, not a `Result`. It is Spatie's one way in to each read.
- **What the adapter has now.** Where a create fails, such as outside a tenant with a tenancy package, the query matches no row: the key in an empty set. So it fails closed. Each check denies, and each assign fails with `RoleDoesNotExist` or `PermissionDoesNotExist`. The create returns the adapter's `Error`, which names the fix.
- **Stays.** The read gives Spatie's error, not the adapter's. The README's "Limits" says so.

### SP-2: the unique indexes name no tenant

Done.

- **Before.** `migrate_for` adds unique indexes on `(name, guard_name)`, and on `(team_id, name, guard_name)` with teams. So two tenants in one database couldn't each have a role `admin`.
- **Why the adapter can't change them in place.** `migrate_for` builds the indexes, and has no hook for their columns.
- **What the adapter has now.** `create_tables` and `add_tenant_columns` drop each index and add it again with `tenant_id`. `tests/tenant_tables.rs` reads the indexes of the schema, with and without teams.
- **Stays.** A later Spatie release that renames an index breaks the step. The canary of redhaven-maintenance doesn't cover Spatie, so the adapter pins `0.1.7` and a new release is a change of this repository.

### SP-3: the catalog of permission names spans tenants

Done.

- **Before.** `cached_permission_names` keeps one cache entry, under `cache_key`, for the application.
- **Why the adapter can't fix Spatie's.** The key is in Spatie's config. No hook makes it the tenant's, and the registrar reads it once.
- **What the adapter has now.** `TenantPermission::names` reads the names of the work's tenant, with no cache. `each_tenant_reads_the_names_of_its_own_permissions` in `tests/tenants.rs` checks it, and the oracle checks it as `Op::Names`.
- **Stays.** Spatie's listing holds the names of every tenant. `spatie_s_catalog_of_permission_names_is_one_for_every_tenant` pins it, and `Finding::Catalog` is in `OPEN` of the oracle. The application reads with `TenantPermission::names`.

### SP-4: Spatie's helpers name its own models

Done.

- **Before.** `HasRoles`, `permission_to`, and the role helpers resolve `Registrar<Role>`, and read `Role` or `TeamRole`.
- **Why the adapter can't reach Spatie's.** The models are named in Spatie's code, not taken as a type parameter.
- **What the adapter has now.** `HasTenantRoles` has the methods of `HasRoles`, and resolves `TenantRegistrar`. `TenantRole` and `TenantTeamRole` have the role helpers. Spatie's `PermissionTo::<TenantRole>::new` and `PermissionMiddleware<U, TenantRole>` take the adapter's role already. `tests/tenants.rs` calls each method in two tenants.
- **Stays.** Spatie's own helpers read Spatie's models. The README names the adapter's in their place.

### SP-5: the console commands run in no tenant

Stays.

- **Before.** `permission:create-role` and the other commands write rows of no tenant.
- **Why.** The commands take no tenant, and a tenancy package doesn't run them in one.
- **What the adapter has now.** With a tenancy package, their creates fail with `Error::Outside`. Without one, they write rows of no tenant, as Spatie alone does.
- **Done when.** Tenantry runs a command in a tenant, and the command writes the tenant's role.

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

Done.

- **Before.** Spatie's deletes the assignments of a model by its type and its ID, with no scope.
- **What the adapter has now.** Its own `delete_model_assignments` deletes the rows whose role or permission is the work's tenant's. `deleting_a_model_s_assignments_keeps_those_of_the_other_tenants` in `tests/tenants.rs` checks it, `tests/lifecycle.rs` models it, and the oracle checks it as `Op::Unassign`.
- **Stays.** Spatie's own call deletes in each tenant. `spatie_s_delete_of_a_model_s_assignments_deletes_them_in_each_tenant` pins it, and the README names the adapter's in its place.

### RT-1: work after its tenant's delete

Open, in `redhaven-tenant-contract` and Tenantry.

- **Before.** In one database, `redhaven_tenantry::run` with a deleted tenant's ID still runs the work. So a late job writes a role, a media item, an activity, a tag, or a webhook call of the deleted tenant, and no delete removes it.
- **Why the adapter can't stop it.** `redhaven-tenant-contract` says which tenant the work is for, not whether it exists.
- **What the adapter has now.** Each adapter's `tests/lifecycle.rs` models it: in one database, a create during the delete leaves a row, and the media library's add leaves its file too. `work_as_a_deleted_tenant_writes_its_rows_in_one_database_alone`, `work_as_a_deleted_tenant_writes_its_media_in_one_database_alone`, `work_as_a_deleted_tenant_logs_its_activity_in_one_database_alone`, `work_as_a_deleted_tenant_creates_its_tag_in_one_database_alone`, and `work_as_a_deleted_tenant_stores_its_call_in_one_database_alone` in `with-tenantry/` check it. With a database for each tenant, the work fails, because the database's connection is gone.
- **Done when.** Tenantry's `run` refuses a deleted tenant, or `redhaven-tenant-contract` says that a tenant is gone, and the model's fault in one database is gone.

### ML-1: Spatie's migrations aren't functions

Done.

- **Before.** Spatie's provider runs its two migrations, which it embeds. A tenancy package's tenant migrations can't call them.
- **What the adapter has now.** `create_tables` creates the same tables, then adds the tenant columns. The application registers Spatie's provider with `without_migrations()`. `tests/tenant_tables.rs` checks that `create_tables` makes the tables of Spatie's migrations and `add_tenant_columns`.
- **Stays.** A later Spatie release that changes its tables fails the test, and needs a new function of the adapter.

### ML-2: Spatie's `MediaJob` carries no tenant

Stays.

- **Before.** Spatie queues each conversion and each set of responsive images in `MediaJob`, which a worker runs outside every tenant.
- **Why the adapter can't reach it.** The job is Spatie's own, with no middleware, and the adapter can't name Tenantry's `in_tenant`.
- **What the adapter has now.** `MediaJob` fails with `Error::Outside`, and retries. The README shows a job of the application for `conversion_job`, which carries the tenant. `the_application_s_conversion_job_runs_in_its_tenant` and `spatie_s_conversion_job_runs_outside_every_tenant_and_fails` in `with-tenantry/` check both. `CleanupMedia` needs no tenant: it deletes paths, and reads no row.
- **Done when.** `redhaven-tenant-contract` carries a tenant through a queue, and Spatie's job runs in it.

### ML-3: the temporary uploads' query can't fail

Stays.

- **Before.** `TemporaryUploadModel::upload_query` returns a `Builder<Self>`.
- **What the adapter has now.** Where the tenant is unknown, the query matches no row. Each create fails in the model's `creating` hook, with the adapter's error.

### ML-4: the console commands run in no tenant

Stays.

- **Before.** `media-library:clean`, `media-library:clear`, and `media-library:regenerate` page through each media item.
- **What the adapter has now.** With a tenancy package, they fail with `Error::Outside`. Without one, they work on the media of no tenant, as Spatie alone does.
- **Done when.** Tenantry runs a command in a tenant.

### ML-5: a tenant's directory is Tenantry's

Stays, until `redhaven-tenant-contract` names a tenant's directory.

- **Before.** Spatie puts each file at `<id>/<uuid>/<name>` on its disk.
- **What the adapter has now.** `TenantPathGenerator` puts a tenant's files under `tenants/<tenant>`, the directory that Tenantry's `tenants::delete` deletes from each disk. A tenant's ID that names no single directory is `Error::UnsafeTenant`. `the_delete_of_a_tenant_deletes_its_media_and_its_files` in `with-tenantry/` checks the delete.
- **Stays.** Another tenancy package deletes another directory, or none.
- **Done when.** `redhaven-tenant-contract` names the directory of a tenant, and the adapter reads it.

### ML-6: a failed add keeps its file

Stays.

- **Before.** Spatie writes a file inside the transaction of its add. When the add fails, it deletes the file if its `find` says the row is gone.
- **Why the adapter can't fix it.** When the find itself fails, as on a tenant's dropped database, Spatie keeps the file. A disk has no transaction, and the cleanup is in Spatie's code.
- **What the adapter has now.** `tests/lifecycle.rs` models it: with a database for each tenant, an add during the delete can leave a file of the deleted tenant.
- **Stays.** The README's Limits say so. The application doesn't add media to a tenant that it is deleting.

### AL-1: Spatie's migration is a set, not a function

Done.

- **Before.** Spatie's provider runs its migration of `activity_log`. `migrations()` gives it as a `db::Migrations` set, whose step is private. A tenancy package's tenant migrations, such as Tenantry's `TenantMigrations`, can't take the set or call the step.
- **What the adapter has now.** `create_tables` creates the same table, then adds the tenant column. The application registers Spatie's provider with `without_migrations()`. `tests/tenant_tables.rs` checks that `create_tables` makes the table of Spatie's migration and `add_tenant_columns`.
- **Stays.** A later Spatie release that changes its table fails the test, and needs a new function of the adapter.

### AL-2: Spatie's query reads every tenant's activities

Done.

- **Before.** `ModelActivityLog::query` reads `db::table` of the logger's table, with the filters of `ActivityQuery`.
- **Why the adapter can't reach Spatie's.** The query has no hook of the `ActivityRecord`, and `ActivityQuery`'s filters are Spatie's own.
- **What the adapter has now.** `TenantActivityQuery` has the same filters, and reads the activities of the work's tenant alone.
- **Stays.** With a database for each tenant, Spatie's query reads the tenant's database, so it holds there. In one database, it reads each tenant's activities: `spatie_s_own_query_reads_the_activities_of_each_tenant_in_one_database` in `tests/tenants.rs` pins it, and `Finding::SpatieQuery` is in `OPEN` of the oracle. The application reads with `TenantActivityQuery`.

### AL-3: the console command runs in no tenant

Stays.

- **Before.** `activitylog:clean` deletes the old activities of the table.
- **What the adapter has now.** `TenantActivity::clean_activities` deletes the activities of the work's tenant alone. With a tenancy package, the command fails with `Error::Outside`: `the_command_that_cleans_the_log_runs_outside_every_tenant_and_is_refused` in `with-tenantry/` checks it. Without one, it cleans the activities of no tenant, as Spatie alone does.
- **Done when.** Tenantry runs a command in a tenant.

### AL-4: a buffer keeps no tenant

Stays.

- **Before.** A logger with `buffer.enabled` keeps each draft until `flush`, which inserts each one.
- **Why the adapter can't reach it.** The insert of `ActivityRecord` runs at the flush, and the draft holds no tenant.
- **What the adapter has now.** A flush writes each activity in the tenant of the flush. `a_buffered_logger_writes_in_the_tenant_of_its_flush` in `tests/tenants.rs` pins it. Spatie's provider refuses a buffer with its observers, so only a logger that the application owns buffers.

### TG-1: Spatie's `Taggable` reaches every tenant

Done.

- **Before.** `Taggable` reads a model's tags through the `TagModel`, but writes `taggables` through the table. Its attach checks the tags' keys against the table, not the model's query.
- **Why the adapter can't reach Spatie's.** The writes and the check have no hook of the `TagModel`.
- **What the adapter has now.** `TenantTaggable` has each call of `Taggable`. Its writes check that each tag is the tenant's, and its sync and detach touch the rows of the tenant's tags alone. `HasTenantTags` gives one for each model.
- **Stays.** In one database, Spatie's `Taggable` takes a tag of another tenant: `spatie_s_taggable_attaches_a_tag_of_another_tenant` in `tests/tenants.rs` pins it. The application tags with `TenantTaggable`.

### TG-2: `TagQuery`'s filters by IDs and by types read every tenant

Done.

- **Before.** `with_any_tags`, `with_all_tags`, `without_tags`, and `with_any_tag_types` read `taggables` with no hook. Its filters by names read through the `TagModel`.
- **What the adapter has now.** `TenantTagQuery` has each filter of `TagQuery`. Its filters by IDs and by types read the assignments of the tenant's tags, and its filters by names call Spatie's.
- **Stays.** In one database, Spatie's filters by IDs and by types read each tenant's assignments: `spatie_s_filters_by_ids_and_by_types_read_the_assignments_of_each_tenant` pins it.

### TG-3: Spatie's types and order reach every tenant

Done.

- **Before.** `Tags::types` and `Tags::set_order` read and write the table, not the model's query.
- **What the adapter has now.** `TenantTag::types` lists the tenant's types, and `TenantTag::set_order` orders the tenant's tags, with Spatie's errors.
- **Stays.** In one database, Spatie's own reach each tenant: `spatie_s_types_and_order_reach_the_tags_of_each_tenant` pins them, and `Finding::SpatieTypes` is in `OPEN` of the oracle.

### TG-4: a new tag's order counts every tenant

Done.

- **Before.** Spatie's hook of a create gives a tag with no order the table's highest order, plus one.
- **What the adapter has now.** The adapter's hook gives it the tenant's highest, plus one, before Spatie's hook runs. `each_tenant_s_tags_have_an_order_of_their_own` checks it.

### TG-5: a read can't fail

Stays.

- **Before.** Spatie alone reads each tag of the table.
- **Why the adapter can't return an error.** `TagModel::query` returns a `Builder<Self>`, not a `Result`.
- **What the adapter has now.** Where the tenant is unknown, the query matches no row. So it fails closed, and each write and each call of the adapter returns its `Error`.
- **Stays.** The query reads the tenant when it is built. The README's Limits say so.

### TG-6: Spatie's listener takes every tenant's tags

Stays.

- **Before.** `listen` takes each tag of a deleted model, from `taggables`.
- **Why the adapter can't reach it.** The listener writes the table with no hook.
- **What the adapter has now.** A model of one tenant has the tags of its tenant alone, so the listener takes no other tenant's. `spatie_s_listener_takes_each_tag_from_a_deleted_model` checks it.
- **Stays.** A model that several tenants tag, such as a central model, loses its tags of each tenant. The application takes them in each tenant with `TenantTaggable::detach_all`.

### WC-1: Spatie's migration is a set, not a function

Done.

- **Before.** Spatie's provider runs its migration of `webhook_calls`. `migrations!` gives it as a `db::Migrations` set, whose step is private. A tenancy package's tenant migrations can't take the set or call the step.
- **What the adapter has now.** `create_tables` creates the same table, then adds the tenant column. The application registers Spatie's provider with `without_migrations()`. `tests/tenant_tables.rs` checks that `create_tables` makes the table of Spatie's migration and `add_tenant_columns`.
- **Stays.** A later Spatie release that changes its table fails the test, and needs a new function of the adapter.

### WC-2: Spatie's find and prune reach every tenant

Done.

- **Before.** `WebhookCall::find` reads `db::table("webhook_calls")` by the ID, and `WebhookCall::prune` deletes its old rows.
- **Why the adapter can't reach Spatie's.** Both are Spatie's own functions of the table, with no hook of the model.
- **What the adapter has now.** `TenantWebhookCall::find` and `TenantWebhookCall::prune` read and delete the calls of the work's tenant alone.
- **Stays.** With a database for each tenant, Spatie's read the tenant's database, so they hold there. In one database, they reach each tenant's calls: `spatie_s_find_finds_the_call_of_any_tenant` and `spatie_s_prune_deletes_the_old_calls_of_each_tenant` in `tests/tenants.rs` pin them, and `Finding::SpatieFind` and `Finding::SpatiePrune` are in `OPEN` of the oracle. The application finds and prunes with `TenantWebhookCall`.

### WC-3: the console command runs in no tenant

Stays.

- **Before.** `webhook-client:prune` deletes the old calls of the table, with `WebhookCall::prune`.
- **Why the adapter can't reach it.** The command is Spatie's own, and calls Spatie's prune, not the model's.
- **What the adapter has now.** In one database, the command prunes the old calls of each tenant, which keeps no tenant's call past its age. With a database for each tenant, it prunes central's alone. `spatie_s_prune_command_prunes_the_database_of_central_and_the_crate_s_each_tenant` in `with-tenantry/` checks both. The application prunes in each tenant with `TenantWebhookCall::prune`.
- **Done when.** Tenantry runs a command in each tenant.

### WC-4: Spatie's `QueuedJob` carries no tenant

Stays.

- **Before.** `QueuedJob` dispatches the job that its factory makes, and a worker runs it outside every tenant.
- **Why the adapter can't reach it.** The adapter can't name Tenantry's `in_tenant`, and the job is the application's.
- **What the adapter has now.** `TenantWebhookCall` gives the factory the call's tenant. The README shows a job that carries it, and finds the call again in its tenant. `a_job_that_carries_its_tenant_finds_its_call_and_one_without_is_refused` in `with-tenantry/` checks both.
