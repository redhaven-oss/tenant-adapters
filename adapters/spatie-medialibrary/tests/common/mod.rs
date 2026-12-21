#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a part of this module"
)]

use std::path::PathBuf;

use laravel::config::database::ConnectionConfig;
use laravel::config::filesystems::LocalDisk;
use laravel::container::Inject;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::storage;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::{Current, Id};
use redhaven_tenant_spatie_medialibrary::tenant_library;
use spatie_medialibrary::{Media, MediaLibrary, ModelRef};

pub mod deployment;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

/// An application with one database, which has Spatie's tables, and a disk `public` of its own.
pub fn create() -> Application {
    configure().refresh_database().create()
}

/// An application whose library has the tenants, and whose migration is `create_tables`.
pub fn configure() -> ApplicationBuilder {
    base(disk())
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider().without_migrations());
        })
        .with_services(|services| {
            services.instance(library());
        })
}

/// An application with one database and the disk `public` at `root`, and nothing of Spatie's.
pub fn base(root: PathBuf) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database());
            config
                .filesystems
                .add_disk("public", LocalDisk::new(root.clone()).public());
        })
}

/// A new, empty directory for the disk of one application. It stays after the test, in the
/// target directory, so a failed test leaves its files to read.
pub fn disk() -> PathBuf {
    let parent = format!("{}/disks", env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&parent).unwrap();
    tempfile::tempdir_in(parent).unwrap().keep()
}

/// A library of Spatie's, with the tenants.
pub fn library() -> MediaLibrary {
    let mut library = MediaLibrary::new();
    tenant_library(&mut library);
    library
}

/// The database of the application. `TENANT_ADAPTERS_TEST_DATABASE` holds the URL of a PostgreSQL,
/// MySQL, or MariaDB database. Without it, the connection gets a new, empty SQLite database.
pub fn database() -> ConnectionConfig {
    match std::env::var("TENANT_ADAPTERS_TEST_DATABASE") {
        Ok(url) => ConnectionConfig::new(url),
        Err(_) => memory(),
    }
}

/// A new, empty SQLite database in memory. Each connection of a pool would have its own, so the
/// pool has one.
pub fn memory() -> ConnectionConfig {
    let mut connection = ConnectionConfig::new("sqlite::memory:");
    connection.max_connections = 1;
    connection
}

pub fn tenant(id: &str) -> Current {
    Current::Tenant(Id::from(id))
}

/// The library of the application.
pub async fn media_library() -> laravel::Result<Inject<MediaLibrary>> {
    laravel::resolve::<MediaLibrary>().await
}

/// The article `id`, which owns media.
pub fn article(id: i64) -> ModelRef {
    ModelRef::new("article", id)
}

/// Adds the file `name`, which holds `name`, to the collection `photos` of the article `id`.
pub async fn add(id: i64, name: &str) -> spatie_medialibrary::Result<Media> {
    media_library()
        .await?
        .add_media_from_bytes(&article(id), name, name.as_bytes())
        .to_media_collection("photos", None)
        .await
}

/// The file name of each media item of the article `id`, in the collection `photos`, in order.
pub async fn names(id: i64) -> spatie_medialibrary::Result<Vec<String>> {
    let media = media_library()
        .await?
        .get_media(&article(id), "photos")
        .await?;
    let mut names: Vec<_> = media.into_iter().map(|media| media.file_name).collect();
    names.sort_unstable();
    Ok(names)
}

/// The tenant and the file name of each row of `media`, in the order of the tenants, then of the
/// names. `""` is no tenant.
pub async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let rows: Vec<(String, serde_json::Value)> = db::table("media")
        .select(["tenant_id", "data"])
        .get()
        .await?;
    let mut rows: Vec<_> = rows
        .into_iter()
        .map(|(tenant, data)| {
            let data = match data {
                serde_json::Value::String(text) => serde_json::from_str(&text).unwrap(),
                data => data,
            };
            (tenant, data["file_name"].as_str().unwrap().to_owned())
        })
        .collect();
    rows.sort_unstable();
    Ok(rows)
}

/// A row of `rows`.
pub fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

/// How many rows `table` holds.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// Whether the disk `public` holds the file `path`.
pub async fn exists(path: &str) -> laravel::Result<bool> {
    storage::disk("public")?.exists(path).await
}

/// The crate's error.
pub type AdapterError = redhaven_tenant_spatie_medialibrary::Error;

/// An error that holds the crate's error: the framework's, or Spatie's, whose `Error::Framework`
/// holds it.
pub trait Holds {
    /// The crate's error in `self`.
    fn held(&self) -> Option<&AdapterError>;
}

impl Holds for laravel::Error {
    fn held(&self) -> Option<&AdapterError> {
        self.downcast_ref::<AdapterError>()
            .or_else(|| self.downcast_ref::<spatie_medialibrary::Error>()?.held())
            .or_else(|| self.chain().find_map(in_chain))
    }
}

impl Holds for spatie_medialibrary::Error {
    fn held(&self) -> Option<&AdapterError> {
        in_chain(self)
    }
}

fn in_chain<'a>(error: &'a (dyn std::error::Error + 'static)) -> Option<&'a AdapterError> {
    let mut next = Some(error);
    while let Some(error) = next {
        if let Some(found) = error.downcast_ref::<AdapterError>() {
            return Some(found);
        }
        next = error.source();
    }
    None
}

/// The error of the crate in `error`.
pub fn adapter(error: &(impl Holds + std::fmt::Display)) -> &AdapterError {
    error
        .held()
        .unwrap_or_else(|| panic!("an error of the adapter, not: {error}"))
}

/// Whether the crate's error in `error` is `Error::Outside`.
pub fn is_outside(error: &(impl Holds + std::fmt::Display)) -> bool {
    matches!(adapter(error), AdapterError::Outside)
}
