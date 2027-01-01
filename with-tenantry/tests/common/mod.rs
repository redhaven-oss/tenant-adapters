#![allow(dead_code, reason = "each test file uses a part of this module")]

use std::collections::BTreeSet;

use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::config::filesystems::LocalDisk;
use laravel::container::Inject;
use laravel::db::{self, Connection, Driver};
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::model;
use laravel::queue::{IntoMiddleware, Queueable, job};
use laravel::testing::prelude::*;
use redhaven_tenantry::{TenantId, in_tenant};
use spatie_medialibrary::{Conversion, MediaLibrary};

laravel::db::migrations!(pub fn app_migrations = "tests/migrations/app");
redhaven_tenantry::tenant_migrations!(pub fn tenant_migrations = "tests/migrations/tenant");

/// An account that roles and permissions are given to. Spatie's provider names a model of the
/// application. The tests give roles to accounts by their key alone, so no table holds them.
#[model(table = "accounts", morph = "account")]
#[derive(Authenticatable)]
pub struct Account {
    pub id: i64,
    pub email: String,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
}

/// A post, whose creates, updates, and deletes Spatie's observers log in `TenantActivity`, and
/// whose tags are `TenantTag`.
#[model(table = "posts", morph = "post")]
pub struct Post {
    pub id: i64,
    pub title: String,
}

impl spatie_tags::HasTags for Post {
    type Tag = redhaven_tenant_spatie_tags::TenantTag;
}

impl spatie_activitylog::ActivityModel for Post {
    fn get_activitylog_options(&self) -> spatie_activitylog::LogOptions {
        spatie_activitylog::LogOptions::defaults().log_only(["title"])
    }
}

/// Spatie's media library with the tenants, as the adapter's README sets it up. Its conversions
/// run in [`Convert`], which carries the tenant. A photo has the conversion `thumb`.
pub fn media_library() -> MediaLibrary {
    let mut library = MediaLibrary::new();
    redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);
    library
        .conversion_job(|media_id, conversion| Convert {
            media_id,
            conversion,
            tenant_id: redhaven_tenantry::id().ok(),
        })
        .register_conversion("photo", Conversion::new("thumb").width(8).non_optimized());
    library
}

/// The application's job of a conversion of Spatie's: Spatie's `MediaJob`, with the tenant of the
/// work that dispatched it.
#[derive(Queueable)]
pub struct Convert {
    pub media_id: i64,
    pub conversion: Conversion,
    pub tenant_id: Option<TenantId>,
}

#[job]
impl Convert {
    fn middleware(&self) -> impl IntoMiddleware {
        self.tenant_id.clone().map(in_tenant)
    }

    async fn handle(self, library: Inject<MediaLibrary>) -> laravel::Result<()> {
        library
            .perform_conversion(self.media_id, &self.conversion)
            .await?;
        Ok(())
    }
}

pub fn tenant_id(text: &str) -> TenantId {
    text.parse().unwrap()
}

/// The two ways that Tenantry keeps a tenant's data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// The tenants share the application's database.
    OneDatabase,
    /// Each tenant has a database of its own.
    DatabaseForEachTenant,
}

pub const MODES: [Mode; 2] = [Mode::OneDatabase, Mode::DatabaseForEachTenant];

/// The databases of one test in one mode: on the server of `TENANT_ADAPTERS_TEST_DATABASE`, or
/// SQLite files. Each test has its own, so the tests run at the same time. The application is in
/// the `production` environment: it commits, and a delete drops the tenant's database.
pub struct Deployment {
    name: String,
    pub mode: Mode,
    pub server: Option<String>,
}

impl Deployment {
    pub fn new(name: &str, mode: Mode) -> Self {
        let suffix = match mode {
            Mode::OneDatabase => "one",
            Mode::DatabaseForEachTenant => "each",
        };
        let server = std::env::var("TENANT_ADAPTERS_TEST_DATABASE").ok();

        Self {
            name: format!("{name}_{suffix}"),
            mode,
            server,
        }
    }

    /// The application's database.
    pub fn central(&self) -> String {
        format!("ta_wt_{}", self.name)
    }

    /// A tenant's database is this prefix, then the tenant's ID.
    pub fn prefix(&self) -> String {
        format!("{}_", self.central())
    }

    pub fn directory(&self) -> String {
        format!(
            "{}/with_tenantry/{}",
            env!("CARGO_TARGET_TMPDIR"),
            self.name
        )
    }

    /// The root of the disk `public`.
    pub fn disk(&self) -> std::path::PathBuf {
        std::path::Path::new(&self.directory()).join("disk")
    }

    /// The URL of the database `database`.
    pub fn url(&self, database: &str) -> String {
        let Some(url) = &self.server else {
            let directory = self.directory();
            return format!("sqlite://{directory}/{database}.sqlite?mode=rwc&busy_timeout=60000");
        };

        format!("{}{database}", &url[..=url.rfind('/').unwrap()])
    }

    /// The application, with Tenantry in the deployment's mode, as `configure` gives it. It has
    /// each Spatie package that an adapter adapts, as an application with several of them does:
    /// Spatie's permissions with `TenantRole`, Spatie's media library with the tenants, whose
    /// disk `public` is in the deployment's directory, and Spatie's activity log in
    /// `TenantActivity`, whose observers log each write of a `Post`, and Spatie's tags in
    /// `TenantTag`, whose listener takes each tag from a deleted `Post`, and Spatie's webhook client,
    /// whose calls the crate's model stores.
    pub fn app(
        &self,
        configure: impl FnOnce(ApplicationBuilder) -> ApplicationBuilder,
    ) -> Application {
        let provider = redhaven_tenantry::TenantryServiceProvider::new()
            .identify(redhaven_tenantry::by::domain());
        let provider = match self.mode {
            Mode::OneDatabase => provider,
            Mode::DatabaseForEachTenant => provider.tenant_database(tenant_migrations()),
        };
        let central = self.url(&self.central());
        let disk = self.disk();
        let builder = Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("APP_ENV", "production")
            .with_env("CENTRAL_DOMAINS", "app.test")
            .with_env("TENANT_DATABASE_PREFIX", self.prefix())
            .with_migrations(app_migrations())
            .with_config(move |config, _| {
                config.database.default = "app".into();
                config
                    .database
                    .add_connection("app", ConnectionConfig::new(central.clone()));
                config
                    .filesystems
                    .add_disk("public", LocalDisk::new(disk.clone()).public());
            })
            .with_providers(|providers| {
                providers.add(provider);
                providers.add(spatie_permission::service_provider::<
                    Account,
                    redhaven_tenant_spatie_permission::TenantRole,
                >());
                providers.add(spatie_medialibrary::service_provider().without_migrations());
                providers.add(
                    spatie_activitylog::service_provider_with_model::<
                        redhaven_tenant_spatie_activitylog::TenantActivity,
                    >()
                    .without_migrations(),
                );
                providers.add(spatie_tags::service_provider());
                providers
                    .add(spatie_laravel_webhook_client::service_provider().without_migrations());
            })
            .with_services(|services| {
                services.instance(media_library());
            })
            .with_events(|events, _| {
                spatie_activitylog::observe_with_model::<
                    Post,
                    redhaven_tenant_spatie_activitylog::TenantActivity,
                >(events);
                spatie_tags::listen::<Post>(events);
            });

        let unopened =
            "Tenantry's boot in `production` refuses writes when it can't open the database";
        std::fs::create_dir_all(self.directory()).expect(unopened);
        configure(builder).create()
    }

    /// Runs `test` in `app`, on new databases, after the application's migrations. Tenantry's boot
    /// in `production` reads the database before the reset, so the reset closes the pools that the
    /// boot opened, and the work after it opens new ones on the new databases.
    pub async fn run(&self, app: Application, test: impl AsyncFnOnce() -> laravel::Result<()>) {
        app.clone()
            .scope(async || {
                self.reset().await.unwrap();
                db::manager().disconnect("app");
                app.command("migrate --force").await.assert_successful();
                test().await.unwrap();
            })
            .await;
    }

    /// Removes the databases and the files that an earlier run of the test left.
    async fn reset(&self) -> laravel::Result<()> {
        let _ = std::fs::remove_dir_all(self.directory());
        std::fs::create_dir_all(self.directory())?;
        let Some(server) = self.server() else {
            return Ok(());
        };
        let left = self.databases(&server).await?;
        for database in left.iter().chain([&self.central()]) {
            let force = match server.driver() {
                Driver::Postgres => " WITH (FORCE)",
                _ => "",
            };
            let drop = format!("DROP DATABASE IF EXISTS {database}{force}");
            server.query(trusted(drop)).statement().await?;
        }
        let create = format!("CREATE DATABASE {}", self.central());
        server.query(trusted(create)).statement().await?;
        server.close().await;

        Ok(())
    }

    /// A connection to the server, on the database that always exists.
    fn server(&self) -> Option<Connection> {
        let mut server = ConnectionConfig::new(self.server.clone()?);
        server.max_connections = 1;

        Some(db::manager().connect(server).unwrap())
    }

    /// The tenants' databases that the server has.
    async fn databases(&self, server: &Connection) -> laravel::Result<BTreeSet<String>> {
        let names = match server.driver() {
            Driver::Postgres => "SELECT datname::text FROM pg_database",
            _ => "SELECT CAST(schema_name AS CHAR) FROM information_schema.schemata",
        };
        let names = server.query(names).select_as::<String>().await?;
        let prefix = self.prefix();

        Ok(names
            .into_iter()
            .filter(|name| name.starts_with(&prefix))
            .collect())
    }

    /// Whether the database of the tenant `id` has `table`. On a server, the database goes with
    /// the tenant's delete. A SQLite file stays, without its tables.
    pub async fn tenant_has_table(&self, id: &str, table: &str) -> laravel::Result<bool> {
        let database = format!("{}{id}", self.prefix());
        if let Some(server) = self.server() {
            let databases = self.databases(&server).await?;
            server.close().await;
            if !databases.contains(&database) {
                return Ok(false);
            }
        }
        let mut tenant = ConnectionConfig::new(self.url(&database));
        tenant.max_connections = 1;
        let tenant = db::manager().connect(tenant)?;
        let has = tenant.schema().has_table(table).await?;
        tenant.close().await;

        Ok(has)
    }
}

/// SQL that names a database, which no value can bind.
#[expect(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "a database's name is no value that SQL can bind"
)]
fn trusted(sql: String) -> db::AssertSqlSafe<String> {
    db::AssertSqlSafe(sql)
}
