# Requests to spatie/laravel-permission-rust

Checked against `spatie-laravel-permission` 0.1.7. Each section below is one issue: its heading is the title, and the rest is the body.

The adapter is `redhaven-tenant-spatie-permission`. It holds each tenant's roles and permissions in the same tables, with a `tenant_id` column, and reads the tenant from `redhaven-tenant`. It changes no code of the package.

## 1. Let `GrantModel::query` fail

Gap: SP-1.

**What happens now.** `GrantModel::query() -> Builder<Self>`, in `src/models.rs`, is the one way in to each read of a role or a permission. It can't return an error.

**What it costs.** Outside a tenant, the adapter has no tenant to filter by. It can't return its own error, so it returns a query that matches no row. A check then denies, and an assign fails with `RoleDoesNotExist` or `PermissionDoesNotExist`. The application gets an error that hides the cause.

**The hook.** A fallible query, whose default calls the current one:

```rust
pub trait GrantModel: Model<Key: PermissionKey> + std::fmt::Debug {
    fn query() -> Builder<Self>;

    fn try_query() -> Result<Builder<Self>> {
        Ok(Self::query())
    }
}
```

The registrar, the assignments, and the scopes call `try_query`.

**What the adapter does with it.** `try_query` returns the adapter's error outside a tenant. `tests/tenants.rs` then checks that a read outside a tenant returns that error, and not `RoleDoesNotExist`.

## 2. Give the unique indexes the model's scope columns

Gap: SP-2.

**What happens now.** `migrate_for`, in `src/schema.rs`, adds unique indexes on `(name, guard_name)`, and on `(team, name, guard_name)` with teams. `additional_columns` runs after them, and can't change them.

**What it costs.** Two tenants in one database can't each have a role `admin`. The adapter drops each index after `migrate_for`, and adds it again with `tenant_id` first. A release that renames an index breaks that step.

**The hook.** Columns that each unique index of the model starts with:

```rust
pub trait GrantModel: Model<Key: PermissionKey> + std::fmt::Debug {
    const UNIQUE_SCOPE: &'static [&'static str] = &[];
}
```

`migrate_for` puts them first in each unique index of the model, with teams and without.

**What the adapter does with it.** `TenantRole` and `TenantPermission` set `UNIQUE_SCOPE = &["tenant_id"]`. The adapter drops no index. `tests/tenant_tables.rs` checks the same indexes.

## 3. Pass the driver to `additional_columns`

Gap: SP-2.

**What happens now.** `GrantModel::additional_columns(table: &mut Blueprint)` gets the table, and no driver.

**What it costs.** On MySQL and MariaDB, the tenant column needs a binary collation, so that `acme` and `Acme` are two tenants. Each driver names it differently. The adapter can't choose it in `additional_columns`, so it adds the column in a step of its own after `migrate_for`.

**The hook.** A second method with the driver, whose default calls the first:

```rust
fn additional_columns_for(table: &mut Blueprint, driver: Driver) {
    let _ = driver;
    Self::additional_columns(table);
}
```

`migrate_for` calls it with `tx.driver()`.

**What the adapter does with it.** It adds `tenant_id` in `additional_columns_for`. With request 2, `create_tables` is `migrate_for` alone.

## 4. Let the model name the cache key of the permission names

Gap: SP-3.

**What happens now.** `Registrar::cached_permission_names` and `forget_cached_permissions`, in `src/registrar.rs`, keep one entry under `config.cache_key`.

**What it costs.** In one database, the listing holds the permission names of every tenant. The first tenant to read it fills it for each of the others.

**The hook.** A key of the permission model, whose default is the config's:

```rust
pub trait PermissionModel: GrantModel {
    fn catalog_cache_key(config: &PermissionConfig) -> Result<String> {
        Ok(config.cache_key.clone())
    }
}
```

The two methods of the registrar read and forget that key.

**What the adapter does with it.** `TenantPermission` returns the config's key with the tenant's ID after it, and its error outside a tenant. The test that pins the shared listing then asserts that each tenant reads its own names.

## 5. Let `HasRoles` and the role helpers take the role model

Gap: SP-4.

**What happens now.**

- `HasRoles`, in `src/has_roles.rs`, resolves `PermissionRegistrar`, which is `Registrar<Role>`.
- The free function `permission_to` builds a `PermissionTo<Role>`.
- `give_permission_to` and the other role helpers are methods of `Role` and `TeamRole` alone, from the `role_helpers!` macro of `src/assignments.rs`.

`PermissionTo::<R>::new` and `PermissionMiddleware<U, R>` already take any `RoleModel`.

**What it costs.** An application with its own `RoleModel` can't use these helpers. Each call reads Spatie's own models, which have no tenant. The application calls the registrar of its model in their place.

**The hook.**

- `HasRoles` takes the role model, with Spatie's as its default: `pub trait HasRoles<R: RoleModel = Role>`.
- The role helpers are a trait with a blanket impl for each `RoleModel`, in place of the macro.

**What the adapter does with it.** Its README points to `HasRoles<TenantRole>` and the helpers of `TenantRole`. A test of `tests/tenants.rs` calls them in two tenants.

## 6. A scope for the pivot tables

Gaps: SP-7 and SP-8.

**What happens now.**

- `migrate_for` creates `role_has_permissions`, `model_has_roles`, and `model_has_permissions` with fixed columns.
- The assignments write and read them with no hook of the model.
- `Registrar::delete_model_assignments` deletes a model's rows by its type and its ID alone.

**What it costs.**

- The pivots hold no `tenant_id`. The adapter relies on the foreign keys to the roles and permissions. So the delete of a tenant relies on the cascade, and nothing checks that the role and the permission of one assign are of one tenant.
- With user IDs that repeat across tenants, `delete_model_assignments` deletes the user's assignments in each tenant.

**The hook.** Columns and values of the role model's scope, on each pivot:

```rust
pub trait RoleModel: GrantModel {
    fn pivot_columns(table: &mut Blueprint, driver: Driver) {}

    fn pivot_scope() -> Result<Vec<(&'static str, db::Value)>> {
        Ok(Vec::new())
    }
}
```

`migrate_for` calls `pivot_columns` for each pivot. The assignments write the scope's values in each pivot row, and filter each read and each delete of a pivot by them, `delete_model_assignments` too.

**What the adapter does with it.**

- Each pivot gets `tenant_id`, and the delete of a tenant deletes its rows.
- `delete_model_assignments` deletes in the work's tenant alone.
- `tests/tenant_tables.rs` and `tests/tenants.rs` check both.
