# Requests to the upstream packages

This folder holds drafts of the hooks to ask Spatie for. Each one is an issue, ready to post on the package's repository. The maintainer of this repository posts them. No draft has been posted yet.

Each request names the gap of `ROADMAP.md` that it closes, and the version of the package that it was checked against. When a package releases a version, check its request again before posting it.

| File | Repository | Requests |
| --- | --- | --- |
| [`spatie-laravel-permission.md`](spatie-laravel-permission.md) | [spatie/laravel-permission-rust](https://github.com/spatie/laravel-permission-rust) | 6 |
| [`spatie-laravel-medialibrary.md`](spatie-laravel-medialibrary.md) | [spatie/laravel-medialibrary-rust](https://github.com/spatie/laravel-medialibrary-rust) | 5 |
| [`spatie-laravel-activitylog.md`](spatie-laravel-activitylog.md) | [spatie/laravel-activitylog-rust](https://github.com/spatie/laravel-activitylog-rust) | 4 |

## How a request is written

- **What happens now.** The code of the package, by file and function.
- **What it costs.** What an application with tenants in one database can't do.
- **The hook.** A sketch. Its default keeps the package's behaviour, so an application without tenants changes nothing.
- **What the adapter does with it.** The adapter's code, and the test that changes.

## Rows of the Upstream limits tables with no request

- **The console commands** of each package take no tenant. The package can't know the tenants. The tenancy package runs a command in a tenant, so that request goes to Tenantry.
- **The keys of the permission models** are each database's own IDs. Spatie already has the hook, `GrantModel::grant_key`, and the adapter overrides it.
- **`MediaJob` carries no tenant.** `MediaLibrary::conversion_job` and `responsive_job` already replace it with a job of the application, which carries the tenant. `CleanupMedia` reads no row, so it needs no tenant.
- **`PathGenerator` is synchronous.** The adapter reads the tenant without waiting, so it only needs the generator to fail. That is the media library's request 3.
- **The rows of `redhaven-tenant`**: a tenant's directory, and whether a tenant was deleted. They go to `redhaven-tenant` and Tenantry, not to Spatie.
