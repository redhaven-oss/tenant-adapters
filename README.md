# tenant-adapters

Adapters that make Laravel Rust packages tenant-aware, through [`redhaven-tenant-contract`](https://crates.io/crates/redhaven-tenant-contract).

Each adapter is a crate of its own, with its own version, published to crates.io. It reads the work's tenant from `redhaven-tenant-contract`, so it works with any tenancy package that speaks it, such as [Tenantry](https://crates.io/crates/redhaven-tenantry). A program without a tenancy package works as it does with the package alone.

| Crate | Adapts | Folder |
| --- | --- | --- |
| [`redhaven-tenant-spatie-activitylog`](adapters/spatie-activitylog/README.md) | `spatie-laravel-activitylog` | `adapters/spatie-activitylog/` |
| [`redhaven-tenant-spatie-tags`](adapters/spatie-tags/README.md) | `spatie-laravel-tags` | `adapters/spatie-tags/` |
| [`redhaven-tenant-spatie-webhook-client`](adapters/spatie-webhook-client/README.md) | `spatie-laravel-webhook-client` | `adapters/spatie-webhook-client/` |
| [`redhaven-tenant-spatie-medialibrary`](adapters/spatie-medialibrary/README.md) | `spatie-laravel-medialibrary` | `adapters/spatie-medialibrary/` |
| [`redhaven-tenant-spatie-permission`](adapters/spatie-permission/README.md) | `spatie-laravel-permission` | `adapters/spatie-permission/` |

Each adapter's README says how a tenant maps onto the package's tables, its limits, and what the crate does where the package has no hook. [`ROADMAP.md`](ROADMAP.md) lists the gaps. [`CONTRIBUTING.md`](CONTRIBUTING.md) says how to work here, and [`AGENTS.md`](AGENTS.md) lists the checks.

## License

MIT.
