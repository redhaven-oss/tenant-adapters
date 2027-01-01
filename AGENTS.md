# tenant-adapters

Each crate of `adapters/` makes one Laravel Rust package tenant-aware, through `redhaven-tenant-contract`. Each one is published on its own, with its own version.

Run `scripts/check` before you finish a change. It runs what CI runs on SQLite. CI also runs the tests on PostgreSQL, MySQL, and MariaDB. To run them on one of those, set `TENANT_ADAPTERS_TEST_DATABASE` to its URL, as `.github/workflows/tests.yml` does.

## Rules are checks

Each rule of this repository is a check, and each failure names its fix.

For the workspace:

- `Cargo.toml`: the lints for each target. `clippy.toml`: what a test may do that the library may not. A banned function or type goes there, with its fix as the `reason`. A spawn that loses the tenant is banned there.
- `rules/src/lib.rs`: the lints of each adapter's library. Each adapter's `src/lib.rs` starts with the same block.
- `rules/tests/architecture.rs`, for each adapter in `ADAPTERS`. The rules that the Red Haven repositories share are in `tests/architecture/`, and a test of it calls each one.
  - Which module uses which, in its `layers`, and which modules use each framework surface, in its `surfaces` and in `SURFACES`.
  - No hidden item of the framework, no `//` comments in the library, and no doc lines on items that aren't `pub`.
  - No logic in a function named `new` or in an `impl Default`, because cargo-mutants makes no mutant there.
  - Its name is `redhaven-tenant-<vendor>-<package>`. It depends on `redhaven-tenant-contract = "1"` and on the package it adapts, and never on `redhaven-tenantry`.
  - It declares each table that holds tenant rows with `tenant_table!`.
  - It has the features `database-mysql`, `database-postgres`, and `database-sqlite`, the docs.rs metadata, and an `exclude` that names each tool of the repository.
  - Its README names the version of `laravel-rust` that its `Cargo.toml` needs, and its own.
  - The `[dependencies]` of its README name each crate that its examples name by path, with the version of `readme/Cargo.toml`.
  - It has the tests in `TESTS`, a README with `## Limits` and `## Upstream limits`, and an oracle in `with-tenantry/tests/`.
  - No name of a `Deployment` in `with-tenantry/tests/` starts another, because those tests find the tenants' databases by the prefix of the name.
  - Each member of the workspace outside `adapters/` has `publish = false`. So does each package that the workspace excludes, and `scripts/check` runs its tests.
- `readme/`: the Rust examples of each adapter's README, compiled and run in one application. It is never published. `readme/tests/examples.rs` fails when a Rust example of a README isn't code of `readme/` too, token for token. Change both together. An example that doesn't compile or fails a lint there is wrong, so correct it in the README. Give it real code around it, and never an `allow`.
- `.github/shared.sha256`: the files that the Red Haven repositories share. Never change one here. Change it in `shared/` of redhaven-oss/redhaven-maintenance. `scripts/shared-files` fails when one changed.
- The pull requests of the maintenance bot and of Renovate are the maintainer's alone. An agent never approves or merges one.
- `.github/CODEOWNERS` names each file that holds rules. The `rules` job of CI warns when a pull request changes one.

For each adapter, in `adapters/<folder>/`:

- `tests/no_tenancy.rs`: a program without a tenancy package names the tenant tables, and works in a tenant, in central, and outside both.
- `tests/tenants.rs`: the tenants' rows stay apart, and the delete of a tenant removes each of its rows.
- `tests/tenant_tables.rs`: the schema holds the tenant column, and each foreign key that the delete of a tenant needs.
- `tests/production.rs`: applications in the `production` environment, on databases of their own, with writers at once.
- `tests/lifecycle.rs`: a Stateright model of one tenant's rows through create, work, and delete, with a crash at any step. `AWAITS` lists each step of the adapter that the model runs, and the check fails when a step is missing.
- `with-tenantry/tests/<adapter>.rs`: the adapter with Tenantry.
- `with-tenantry/tests/<adapter>_oracle/`: random work of several tenants. After each step, it checks that no row was read or written across tenants, and that the delete of a tenant left none of its rows. `OPEN` in its `known.rs` lists the open findings. A fix removes its entry.
- `scripts/semver <folder>`: CI compares the adapter's public API with its version on crates.io. A break needs a new minor version in its `Cargo.toml`.
- `scripts/mutants-in-diff --adapter <folder>`: CI runs it on each pull request, on each database. A missed mutant is a changed line that no test checks. Run `scripts/mutants-in-diff --last` to see them on SQLite before you push.
- A new version in the adapter's `Cargo.toml` on main publishes it, from `.github/workflows/release.yml`. The run then tags the version `<folder>-v<version>`, such as `spatie-permission-v0.1.0`, and writes the GitHub release of the tag with `scripts/tag-release`. No one does either by hand.

When a review corrects the same mistake twice, add a check instead of a line in this file. Take the first that fits: a type that makes the mistake impossible, a `clippy.toml` entry, a lint, a rule in `rules/tests/architecture.rs`, a behaviour test. Write its message for the next agent, and name the fix in it.

## A new adapter

1. Add its folder to `adapters/` and to `members` of `Cargo.toml`.
2. Add it to `ADAPTERS` in `rules/tests/architecture.rs`, with its layers and surfaces.
3. Add its tests, its README, its oracle, and its lines in `.github/CODEOWNERS`. `cargo test -p redhaven-tenant-adapters-rules` names each one that is missing.
4. Add the README's Rust examples to `readme/`, in a module of `readme/tests/readme.rs`. `cargo test -p redhaven-tenant-adapters-readme --test examples` names each one that is missing.

## Docs

Write doc comments in short sentences, one fact each, in the crate's own words. One thing has one name everywhere. `ROADMAP.md` lists the gaps, and what each adapter does about them.

## Pull requests and releases

The maintainer gives an agent that works at their request this standing permission, for its own pull requests:

- Commit, push, and open the pull request without asking, when the work is ready and you know of no unresolved blocker.
- Merge it without asking, when each check passes, it has no conflict, and each review comment has an answer. Then go on with the next part of the task.
- Release without asking, on the same terms, also when the merge itself publishes.

Ask the maintainer first about new spending, a deletion of data, the disclosure of a security problem, or the direction of the product. A pull request of another person is theirs to decide. What they say in a task wins over this section.
