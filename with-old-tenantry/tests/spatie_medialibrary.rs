//! `redhaven-tenant-spatie-medialibrary` in an application with Tenantry 0.12.0, from crates.io.
//! That Tenantry says nothing through `redhaven-tenant-contract`, so the adapter sees no tenancy package.
//! Its provider sets the config section `redhaven_tenantry::Tenancy`, and the adapter tells it by
//! that.

use std::sync::{Arc, Mutex};

use laravel::config::database::ConnectionConfig;
use laravel::config::filesystems::LocalDisk;
use laravel::container::Inject;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_medialibrary::{Error, TenantTemporaryUpload, tenant_library};
use redhaven_tenantry::{TenantId, TenantryServiceProvider};
use spatie_medialibrary::uploads::TemporaryUploads;
use spatie_medialibrary::{Media, MediaLibrary, ModelRef};

laravel::db::migrations!(fn migrations = "tests/migrations");

/// An application with one database, which has Spatie's tables, and a disk `public` of its own.
/// `TENANT_ADAPTERS_TEST_DATABASE` holds the URL of a PostgreSQL, MySQL, or MariaDB database.
/// Without it, the connection gets a new, empty SQLite database in memory.
fn configure() -> ApplicationBuilder {
    let database = if let Ok(url) = std::env::var("TENANT_ADAPTERS_TEST_DATABASE") {
        ConnectionConfig::new(url)
    } else {
        let mut memory = ConnectionConfig::new("sqlite::memory:");
        memory.max_connections = 1;
        memory
    };
    let parent = format!("{}/disks", env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(&parent).unwrap();
    let disk = tempfile::tempdir_in(parent).unwrap().keep();
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_migrations(migrations())
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database.clone());
            config
                .filesystems
                .add_disk("public", LocalDisk::new(disk.clone()).public());
        })
        .with_services(|services| {
            let mut library = MediaLibrary::new();
            tenant_library(&mut library);
            services.instance(library);
        })
        .refresh_database()
}

fn with_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(TenantryServiceProvider::new());
            providers.add(spatie_medialibrary::service_provider().without_migrations());
        })
        .create()
}

fn without_the_provider() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider().without_migrations());
        })
        .create()
}

/// The SQL of each statement that tries to reach the database from now on.
fn attempts() -> Arc<Mutex<Vec<String>>> {
    let attempts = Arc::new(Mutex::new(Vec::new()));
    db::manager().before_executing({
        let attempts = Arc::clone(&attempts);
        move |query| {
            attempts.lock().unwrap().push(query.sql.clone());
            Ok(())
        }
    });
    attempts
}

fn tenant(id: &str) -> TenantId {
    id.parse().unwrap()
}

async fn library() -> laravel::Result<Inject<MediaLibrary>> {
    laravel::resolve::<MediaLibrary>().await
}

fn note() -> ModelRef {
    ModelRef::new("note", 1_i64)
}

async fn add() -> laravel::Result<Media> {
    let media = library()
        .await?
        .add_media_from_bytes(&note(), "note.txt", &b"note"[..])
        .to_media_collection("files", None)
        .await?;
    Ok(media)
}

/// The file names of the note `1`'s media.
async fn names() -> laravel::Result<Vec<String>> {
    let media = library().await?.get_media(&note(), "files").await?;
    Ok(media.into_iter().map(|media| media.file_name).collect())
}

async fn upload() -> laravel::Result<Media> {
    let mut uploads = TemporaryUploads::<TenantTemporaryUpload>::new((*library().await?).clone())?;
    uploads.preview = None;
    Ok(uploads
        .create("session", "upload.txt", &b"upload"[..], "")
        .await?)
}

/// Whether `error` holds the crate's error that names Tenantry, and its fix. Spatie's
/// `Error::Framework` holds the crate's error as a source, through each error that holds it.
fn is_old_tenantry(error: &laravel::Error) -> bool {
    let old = |cause: &(dyn std::error::Error + 'static)| {
        matches!(
            cause.downcast_ref::<Error>(),
            Some(Error::OldTenantry {
                tenantry: "redhaven-tenantry",
            })
        )
    };
    let mut causes = error
        .downcast_ref::<spatie_medialibrary::Error>()
        .map(|spatie| spatie as &(dyn std::error::Error + 'static));
    let mut held = error
        .downcast_ref::<Error>()
        .is_some_and(|cause| old(cause));
    while let Some(cause) = causes {
        held |= old(cause);
        causes = cause.source();
    }
    held && error
        .to_string()
        .contains("run `cargo update -p redhaven-tenantry`")
}

#[test]
fn the_program_has_no_tenancy_package_that_the_adapter_reads() {
    assert!(redhaven_tenant_contract::tenancy().is_none());
}

#[laravel::test(app = with_the_provider)]
async fn with_the_provider_of_tenantry_0_12_0_each_add_and_read_stops_before_any_sql() {
    let attempts = attempts();

    let done = [
        add().await.map(drop),
        names().await.map(drop),
        upload().await.map(drop),
        redhaven_tenantry::run(tenant("acme"), || async { add().await.map(drop) }).await,
        redhaven_tenantry::run(tenant("acme"), || async { names().await.map(drop) }).await,
    ];

    for done in done {
        let error = done.expect_err("the adapter stops the work");
        assert!(is_old_tenantry(&error), "{error}");
    }
    let written: Vec<_> = attempts
        .lock()
        .unwrap()
        .iter()
        .filter(|sql| sql.contains("media") || sql.contains("temporary_uploads"))
        .cloned()
        .collect();
    assert_eq!(written, Vec::<String>::new());
}

#[laravel::test(app = without_the_provider)]
async fn without_its_provider_tenantry_0_12_0_runs_work_in_tenants_that_share_each_media_item()
-> laravel::Result<()> {
    let added = redhaven_tenantry::run(tenant("acme"), add).await?;

    let in_globex = redhaven_tenantry::run(tenant("globex"), names).await?;

    assert_eq!(in_globex, ["note.txt"]);
    assert!(!added.original_path.starts_with("tenants/"));
    let rows: Vec<(String,)> = db::table("media").select(["tenant_id"]).get().await?;
    assert_eq!(rows, [(String::new(),)]);
    Ok(())
}
