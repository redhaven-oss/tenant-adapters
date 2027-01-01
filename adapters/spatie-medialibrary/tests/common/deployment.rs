//! The database of a test whose writers commit, on connections of their own. See
//! `tests/production.rs`.

use std::future::Future;
use std::sync::Arc;

use laravel::config::database::ConnectionConfig;
use laravel::config::filesystems::LocalDisk;
use laravel::db::{self, Driver};
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use tokio::sync::Barrier;

use super::{disk, library, migrations};

/// The database of one test: a database of its own on the server of
/// `TENANT_ADAPTERS_TEST_DATABASE`, or a SQLite file.
pub struct Deployment {
    pub name: &'static str,
    pub server: Option<String>,
}

impl Deployment {
    pub fn new(name: &'static str) -> Self {
        let server = std::env::var("TENANT_ADAPTERS_TEST_DATABASE").ok();

        Self { name, server }
    }

    /// The database's name. Each adapter has a prefix of its own, so the production tests of two
    /// adapters never share a database.
    pub fn database(&self) -> String {
        format!("spatie_medialibrary_{}", self.name)
    }

    /// The URL of the test's database. A writer of a SQLite file waits up to `busy` milliseconds
    /// for the file's lock.
    pub fn url(&self, busy: u32) -> String {
        let database = self.database();
        let Some(url) = &self.server else {
            let directory = format!("{}/production", env!("CARGO_TARGET_TMPDIR"));
            return format!("sqlite://{directory}/{database}.sqlite?mode=rwc&busy_timeout={busy}");
        };

        format!("{}{database}", &url[..=url.rfind('/').unwrap()])
    }

    /// An application whose default connection, `app`, has room for each writer of a test, and whose
    /// disk `public` is new.
    pub fn configure(&self) -> ApplicationBuilder {
        let mut app = ConnectionConfig::new(self.url(60_000));
        app.max_connections = 16;
        let root = disk();

        Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_env("APP_ENV", "production")
            .with_migrations(migrations())
            .with_config(move |config, _| {
                config.database.default = "app".into();
                config.database.add_connection("app", app.clone());
                config
                    .filesystems
                    .add_disk("public", LocalDisk::new(root.clone()).public());
            })
            .with_providers(|providers| {
                providers.add(spatie_medialibrary::service_provider().without_migrations());
            })
            .with_services(|services| {
                services.instance(library());
            })
    }

    /// Runs `test` in `app`, on a new database with Spatie's tables, and drops the database.
    pub async fn run<T>(
        &self,
        app: Application,
        test: impl AsyncFnOnce() -> laravel::Result<T>,
    ) -> T {
        app.scope(async || {
            self.reset().await.unwrap();
            db::migrate().await.unwrap();
            let done = test().await;
            self.drop().await.unwrap();
            done.unwrap()
        })
        .await
    }

    pub async fn reset(&self) -> laravel::Result<()> {
        let Some(server) = self.server() else {
            let directory = format!("{}/production", env!("CARGO_TARGET_TMPDIR"));
            std::fs::create_dir_all(&directory)?;
            for suffix in ["", "-wal", "-shm", "-journal"] {
                let _ =
                    std::fs::remove_file(format!("{directory}/{}.sqlite{suffix}", self.database()));
            }
            return Ok(());
        };
        self.drop().await?;
        let create = format!("CREATE DATABASE {}", self.database());
        server.query(trusted(create)).statement().await?;
        server.close().await;

        Ok(())
    }

    pub async fn drop(&self) -> laravel::Result<()> {
        let Some(server) = self.server() else {
            return Ok(());
        };
        let force = match server.driver() {
            Driver::Postgres => " WITH (FORCE)",
            _ => "",
        };
        let drop = format!("DROP DATABASE IF EXISTS {}{force}", self.database());
        server.query(trusted(drop)).statement().await?;
        server.close().await;

        Ok(())
    }

    /// A connection to the server, on the database that always exists.
    pub fn server(&self) -> Option<laravel::db::Connection> {
        let mut server = ConnectionConfig::new(self.server.clone()?);
        server.max_connections = 1;

        Some(db::manager().connect(server).unwrap())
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

/// Runs each piece of work at the same moment, each in a task of its own, with a connection of its
/// own. Each piece enters its own scope, so the task loses no tenant.
#[expect(
    clippy::disallowed_methods,
    reason = "each piece of work enters its scope inside its task"
)]
pub async fn together<T, W>(work: impl IntoIterator<Item = W>) -> Vec<T>
where
    W: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let work: Vec<_> = work.into_iter().collect();
    let start = Arc::new(Barrier::new(work.len()));
    let tasks: Vec<_> = work
        .into_iter()
        .map(|work| {
            let start = Arc::clone(&start);
            laravel::task::spawn(async move {
                start.wait().await;
                work.await
            })
        })
        .collect();
    let mut done = Vec::new();
    for task in tasks {
        done.push(task.await.expect("the work doesn't panic"));
    }

    done
}

pub fn driver() -> Driver {
    db::default_connection().unwrap().driver()
}

/// Whether MariaDB checks each row that a transaction writes against its snapshot, as it does from
/// 11.6.2 unless `innodb_snapshot_isolation` is off.
pub async fn snapshot_isolation() -> laravel::Result<bool> {
    if driver() != Driver::MariaDb {
        return Ok(false);
    }
    let on = db::default_connection()?
        .query("SELECT @@innodb_snapshot_isolation")
        .scalar::<i64>()
        .await?;

    Ok(on == Some(1))
}
