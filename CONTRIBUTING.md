# Contributing

Each rule of this repository is a check, and each failure names its fix. [`AGENTS.md`](AGENTS.md) lists the checks, for the workspace and for each adapter. It is for people as much as for agents, so read it first.

## Set up

- Rust 1.99 or later. `rust-version` in `Cargo.toml` names it.
- `cargo install cargo-nextest cargo-mutants cargo-semver-checks`. `scripts/mutants-in-diff` needs the first two, and `scripts/semver` needs the third.
- `jq`, which `scripts/adapters` uses to list the adapters.
- Docker, to run the tests on a database server.

## Before you push

1. Run `scripts/check`. It runs what CI runs on SQLite.
2. If your change reaches a database, run the tests on each server too. Start them as CI does:

   ```sh
   docker run -d --rm --name tenant-adapters-pg -e POSTGRES_PASSWORD=secret -e POSTGRES_DB=tenant_adapters -p 5432:5432 postgres:17
   docker run -d --rm --name tenant-adapters-mysql -e MYSQL_ROOT_PASSWORD=secret -e MYSQL_DATABASE=tenant_adapters -p 3306:3306 mysql:8.4
   docker run -d --rm --name tenant-adapters-mariadb -e MARIADB_ROOT_PASSWORD=secret -e MARIADB_DATABASE=tenant_adapters -p 3307:3306 mariadb:11.7
   ```

   Then `TENANT_ADAPTERS_TEST_DATABASE` names the server for `cargo test`:

   ```sh
   TENANT_ADAPTERS_TEST_DATABASE=postgres://postgres:secret@127.0.0.1:5432/tenant_adapters cargo test
   TENANT_ADAPTERS_TEST_DATABASE=mysql://root:secret@127.0.0.1:3306/tenant_adapters cargo test
   TENANT_ADAPTERS_TEST_DATABASE=mariadb://root:secret@127.0.0.1:3307/tenant_adapters cargo test
   ```

   The account must be able to create databases: each test of `tests/production.rs` and of `with-tenantry/` makes databases of its own. Without `TENANT_ADAPTERS_TEST_DATABASE`, the tests run on SQLite, in memory, and those tests run on SQLite files. Leave the variable unset for SQLite. An empty value is no URL.

   MariaDB runs as production has it, with `innodb_snapshot_isolation` on, its default from 11.6.2. CI also runs each adapter's `tests/production.rs` and `cargo test -p redhaven-tenant-adapters-with-tenantry` after `SET GLOBAL innodb_snapshot_isolation = OFF`, because writers wait for each other without it:

   ```sh
   docker exec tenant-adapters-mariadb mariadb -uroot -psecret -e "SET GLOBAL innodb_snapshot_isolation = OFF"
   ```

   `with-tenantry/` holds the tests of each adapter with Tenantry, a tenancy package. Each test runs an application in the `production` environment, on databases of its own. So they run with the setting on, and off.
3. Run `scripts/mutants-in-diff --last`. A missed mutant is a changed line that no test checks. Add a test that fails for it. `--adapter spatie-permission` limits the run to one adapter. If a line runs only on a server, run the script on that server first, with `TENANT_ADAPTERS_TEST_DATABASE` set.

## When a check fails

Read its message. It says what is wrong and how to fix it. Fix the code, not the check.

If you think a check is wrong, change it in a pull request of its own, and say why. A check is a rule of the repository, so its owner reviews the change.

## Pull requests

Branch from `main`, and open the pull request against `main`. A pull request merges when:

- The owner in [`.github/CODEOWNERS`](.github/CODEOWNERS) approves it. The owner's own pull request needs no approval.
- The `rules` job of CI warns on each file that holds rules. `.github/CODEOWNERS` names those files by their path.
- Each CI job passes: `tests`, `semver` for each adapter, `rules`, and the `mutants` shards of each adapter. CI runs the tests on SQLite, PostgreSQL, MySQL, and MariaDB.
- Each review conversation is resolved.

A push after an approval cancels the approval.

Two rulesets of GitHub enforce these. `Checks` asks for the jobs `passed`, which needs each other job, and `age`. Nobody can bypass it. `Owner` asks for the approval. A pull request that changes only versions of other people's packages, or of Rust, needs no approval when each new version is at least 3 days old. A breaking version of a crate needs one when our public API has its types. The daily run's move to a new `laravel-rust` needs none either, and its merge publishes the new versions of our crates. Both can also hold a repair of our code that Claude made, and need no approval when no test is gone or silenced, and no file that `.github/CODEOWNERS` lists by its path changes. `age` checks this.

A break of an adapter's public API needs a new minor version in its `Cargo.toml`. Its `semver` job fails until it has one.

## The oracles

`with-tenantry/tests/<adapter>_oracle/` runs random work of several tenants, in both modes of Tenantry: a database for each tenant, and one database. After each step, it checks that no row was read or written across tenants. After each delete of a tenant, it checks that none of the tenant's rows is left. `cargo test` runs it with a fixed seed, so each run is the same. To run it with another seed and more steps:

```sh
TENANT_ADAPTERS_ORACLE_SEED=7 TENANT_ADAPTERS_ORACLE_STEPS=2000 scripts/oracles
```

A failure prints the seed, the step, and the steps before it. `OPEN` in the oracle's `known.rs` lists the open findings, which the oracle leaves out. A fix removes its entry, and the oracle checks it from then on. `.github/workflows/oracle.yml` runs each oracle each night with 2000 steps and a new seed.

## The maintenance

[redhaven-maintenance](https://github.com/redhaven-oss/redhaven-maintenance) looks after this repository. Its daily run opens the pull requests that move the crate to a new `laravel-rust`, and tests it with the framework's next release. Renovate opens the ones for other crates, for Actions, and for Rust. When one breaks our code, the daily run lets Claude repair it there.

`.github/shared.sha256` names the files that are the same in each Red Haven repository. `scripts/check` fails when one of them changes here. Change it in `shared/` of redhaven-maintenance, which then opens a pull request here.

`rust-toolchain.toml` names the version of Rust that CI uses, and `rustup` installs it on the first run of `cargo`.

## Agents

Claude Code reads [`CLAUDE.md`](CLAUDE.md), which loads `AGENTS.md`. A hook in `.claude/settings.json` runs `scripts/check` before the agent stops. Other agents read `AGENTS.md`.

An agent works with your account. So its pull requests are yours, and you answer for them in review.

## Releases

Each adapter has its own version. A push to `main` that changes an adapter's `Cargo.toml` runs `.github/workflows/release.yml`. It runs `scripts/check`, `scripts/semver`, and `scripts/publish` for each adapter, which publishes the adapter's version to crates.io. It leaves out a version that crates.io has, so a push without a new version publishes nothing, and a release that stops half way finishes when the job runs again. Then the run tags each version, such as `spatie-permission-v0.1.0`, and writes the GitHub release of the tag, each unless it exists. Anyone who can merge to `main` can release, by raising a version.
