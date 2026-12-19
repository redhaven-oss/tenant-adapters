//! `redhaven-tenant-spatie-medialibrary` with Tenantry, in each of Tenantry's two modes: one
//! database for all tenants, and a database for each tenant.

mod common;

use std::io::Cursor;
use std::sync::Mutex;

use common::*;
use laravel::container::Inject;
use laravel::db;
use laravel::event::Event;
use laravel::queue::events::{JobOutcome, JobProcessed};
use laravel::storage;
use laravel::testing::prelude::*;
use redhaven_tenant_spatie_medialibrary::Error;
use redhaven_tenantry::{central, run, tenants};
use spatie_medialibrary::{Media, MediaLibrary, ModelRef};

async fn library() -> laravel::Result<Inject<MediaLibrary>> {
    laravel::resolve::<MediaLibrary>().await
}

/// The note `1`, which owns text files.
fn note() -> ModelRef {
    ModelRef::new("note", 1_i64)
}

/// Adds the text file `name`, which holds `name`, to the note `1`.
async fn add(name: &str) -> laravel::Result<Media> {
    let media = library()
        .await?
        .add_media_from_bytes(&note(), name, name.as_bytes())
        .to_media_collection("files", None)
        .await?;
    Ok(media)
}

/// The file names of the note `1`'s media, in order.
async fn names() -> laravel::Result<Vec<String>> {
    let media = library().await?.get_media(&note(), "files").await?;
    let mut names: Vec<_> = media.into_iter().map(|media| media.file_name).collect();
    names.sort_unstable();
    Ok(names)
}

/// The tenant and the file name of each row of `media`, on the default connection, in order. `""`
/// is no tenant.
async fn rows() -> laravel::Result<Vec<(String, String)>> {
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

/// How many rows `table` holds, on the default connection.
async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

fn named(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

/// Whether the disk `public` holds `path`.
async fn exists(path: &str) -> laravel::Result<bool> {
    storage::disk("public")?.exists(path).await
}

/// A PNG of 32 by 16 pixels.
fn png() -> Vec<u8> {
    let image = image::RgbImage::from_fn(32, 16, |x, y| {
        image::Rgb([u8::try_from(x).unwrap(), u8::try_from(y).unwrap(), 90])
    });
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

async fn create_acme_and_globex() -> laravel::Result<()> {
    for tenant in ["acme", "globex"] {
        let domain = format!("{tenant}.test");
        tenants::create()
            .id(tenant_id(tenant))
            .domain(&domain)
            .await?;
    }
    Ok(())
}

#[laravel::test]
async fn run_as_two_tenants_gives_each_its_media_and_central_its_own() {
    for mode in MODES {
        let deployment = Deployment::new("ml_runs", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                let acme = run(tenant_id("acme"), || add("acme.txt")).await?;
                let globex = run(tenant_id("globex"), || add("globex.txt")).await?;
                let platform = central(|| add("central.txt")).await?;

                assert_eq!(run(tenant_id("acme"), names).await?, named(&["acme.txt"]));
                assert_eq!(
                    run(tenant_id("globex"), names).await?,
                    named(&["globex.txt"])
                );
                assert_eq!(central(names).await?, named(&["central.txt"]));
                assert!(acme.original_path.starts_with("tenants/acme/"));
                assert!(globex.original_path.starts_with("tenants/globex/"));
                assert!(!platform.original_path.starts_with("tenants/"));
                for media in [&acme, &globex, &platform] {
                    assert!(
                        exists(&media.original_path).await?,
                        "{}",
                        media.original_path
                    );
                }

                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    let all = [
                        row("", "central.txt"),
                        row("acme", "acme.txt"),
                        row("globex", "globex.txt"),
                    ];
                    assert_eq!(in_central, all);
                } else {
                    assert_eq!(in_central, [row("", "central.txt")]);
                    assert_eq!(
                        run(tenant_id("acme"), rows).await?,
                        [row("acme", "acme.txt")]
                    );
                }
                Ok(())
            })
            .await;
    }
}

/// What a request sees: the file names of the note `1`, or the error.
async fn names_of_the_note() -> String {
    match names().await {
        Ok(names) => names.join(","),
        Err(error) => format!("{error}"),
    }
}

/// A request adds the file `upload.txt`, and answers where it is, or the error.
async fn upload() -> String {
    match add("upload.txt").await {
        Ok(media) => media
            .original_path
            .split('/')
            .take(2)
            .collect::<Vec<_>>()
            .join("/"),
        Err(error) => format!("{error}"),
    }
}

fn with_routes(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_routing(|routing, _| {
        routing.api(|route| {
            route.get("/media", names_of_the_note);
            route.get("/uploads", upload);
        });
    })
}

#[laravel::test]
async fn a_request_sees_the_media_of_the_tenant_of_its_domain() {
    for mode in MODES {
        let deployment = Deployment::new("ml_requests", mode);
        let app = deployment.app(with_routes);
        let client = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || add("acme.txt")).await?;
                central(|| add("central.txt")).await?;

                let acme = client.get("http://acme.test/api/media").await;
                assert_eq!(acme.assert_ok().text(), "acme.txt");
                let globex = client.get("http://globex.test/api/media").await;
                assert_eq!(globex.assert_ok().text(), "");
                let platform = client.get("http://app.test/api/media").await;
                assert_eq!(platform.assert_ok().text(), "central.txt");
                let uploaded = client.get("http://acme.test/api/uploads").await;
                assert_eq!(uploaded.assert_ok().text(), "tenants/acme");

                assert_eq!(
                    run(tenant_id("acme"), names).await?,
                    named(&["acme.txt", "upload.txt"])
                );
                assert_eq!(run(tenant_id("globex"), names).await?, named(&[]));
                Ok(())
            })
            .await;
    }
}

/// The application on the queue `database`, whose worker runs each job outside every tenant.
fn on_a_queue(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    app.with_env("QUEUE_CONNECTION", "database")
        .with_env("DB_QUEUE_CONNECTION", "app")
        .with_env("DB_QUEUE_FAILED_CONNECTION", "app")
}

/// The application on the queue `database`, whose library queues Spatie's own job of each
/// conversion, `MediaJob`, which carries no tenant.
fn with_spatie_s_job(
    app: laravel::foundation::ApplicationBuilder,
) -> laravel::foundation::ApplicationBuilder {
    on_a_queue(app)
        .with_services(|services| {
            let mut library = MediaLibrary::new();
            redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);
            library.register_conversion(
                "photo",
                spatie_medialibrary::Conversion::new("thumb")
                    .width(8)
                    .non_optimized(),
            );
            services.instance(library);
        })
        .with_events(|events, _| {
            events.listen(|event: Event<JobProcessed>| async move {
                let error = event.error.as_ref().map(ToString::to_string);
                ATTEMPTS
                    .lock()
                    .unwrap()
                    .push((event.outcome, error.unwrap_or_default()));
            });
        })
}

/// How each attempt of a job of the application `with_spatie_s_job` ended, and its error.
static ATTEMPTS: Mutex<Vec<(JobOutcome, String)>> = Mutex::new(Vec::new());

/// Adds a photo in the tenant `acme`, whose conversion `thumb` the library queues.
async fn add_a_photo() -> laravel::Result<Media> {
    run(tenant_id("acme"), || async {
        let media = library()
            .await?
            .add_media_from_bytes(&ModelRef::new("photo", 1_i64), "photo.png", png())
            .to_media_collection("photos", None)
            .await?;
        Ok::<_, laravel::Error>(media)
    })
    .await
}

/// The photo's media item in the tenant `acme`.
async fn the_photo(id: i64) -> laravel::Result<Media> {
    run(tenant_id("acme"), || async {
        Ok::<_, laravel::Error>(library().await?.find(id).await?)
    })
    .await
}

/// A worker runs each job of Spatie's queue, outside every tenant.
async fn work(worker: &Application) {
    worker
        .command("queue:work --stop-when-empty --queue=media --sleep=0")
        .await
        .assert_successful();
}

#[laravel::test]
async fn the_application_s_conversion_job_runs_in_its_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("ml_jobs", mode);
        let app = deployment.app(on_a_queue);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let added = add_a_photo().await?;
                assert!(!added.has_generated_conversion("thumb"));
                assert_eq!(central(async || count("jobs").await).await?, 1);

                work(&worker).await;

                let converted = the_photo(added.id).await?;
                assert!(converted.has_generated_conversion("thumb"));
                let thumb = &converted.generated_conversions["thumb"];
                assert!(thumb.starts_with("tenants/acme/"), "{thumb}");
                assert!(exists(thumb).await?);
                assert_eq!(central(async || count("failed_jobs").await).await?, 0);
                Ok(())
            })
            .await;
    }
}

/// Spatie's `MediaJob` has no middleware, so it runs outside every tenant, and the adapter refuses
/// it. The README says so in its upstream limits. This test fails once Spatie's job carries the
/// tenant: then remove the limit.
#[laravel::test]
async fn spatie_s_conversion_job_runs_outside_every_tenant_and_fails() {
    for mode in MODES {
        let deployment = Deployment::new("ml_lost_jobs", mode);
        let app = deployment.app(with_spatie_s_job);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let added = add_a_photo().await?;

                work(&worker).await;

                assert!(!the_photo(added.id).await?.has_generated_conversion("thumb"));
                let attempts = std::mem::take(&mut *ATTEMPTS.lock().unwrap());
                assert_eq!(attempts.len(), 1, "{attempts:?}");
                let (outcome, error) = &attempts[0];
                assert_eq!(*outcome, JobOutcome::Retrying);
                assert!(error.contains(&Error::Outside.to_string()), "{error}");
                assert_eq!(central(async || count("jobs").await).await?, 1);
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn tenantrys_spawn_keeps_the_tenant_and_the_framework_s_spawn_loses_it() {
    for mode in MODES {
        let deployment = Deployment::new("ml_spawns", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("acme"), || add("acme.txt")).await?;

                let (kept, lost) = run(tenant_id("acme"), || async {
                    let kept = redhaven_tenantry::spawn(names());
                    #[expect(
                        clippy::disallowed_methods,
                        reason = "the test shows that this spawn loses the tenant"
                    )]
                    let lost = laravel::task::spawn(async { names_of_the_note().await });
                    Ok::<_, laravel::Error>((kept.await, lost.await))
                })
                .await?;

                assert_eq!(kept??, named(&["acme.txt"]));
                assert!(lost?.contains(&Error::Outside.to_string()));
                Ok(())
            })
            .await;
    }
}

#[laravel::test]
async fn the_delete_of_a_tenant_deletes_its_media_and_its_files() {
    for mode in MODES {
        let deployment = Deployment::new("ml_deletes", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                let acme = run(tenant_id("acme"), || add("acme.txt")).await?;
                let globex = run(tenant_id("globex"), || add("globex.txt")).await?;
                let platform = central(|| add("central.txt")).await?;
                let each = mode == Mode::DatabaseForEachTenant;
                assert_eq!(deployment.tenant_has_table("acme", "media").await?, each);

                tenants::delete(tenant_id("acme")).await?;

                assert!(!deployment.tenant_has_table("acme", "media").await?);
                assert!(!exists(&acme.original_path).await?);
                assert!(!deployment.disk().join("tenants/acme").exists());
                assert!(exists(&globex.original_path).await?);
                assert!(exists(&platform.original_path).await?);
                assert_eq!(
                    run(tenant_id("globex"), names).await?,
                    named(&["globex.txt"])
                );
                assert_eq!(central(names).await?, named(&["central.txt"]));
                let left = central(rows).await?;
                if each {
                    assert_eq!(left, [row("", "central.txt")]);
                } else {
                    assert_eq!(left, [row("", "central.txt"), row("globex", "globex.txt")]);
                }
                Ok(())
            })
            .await;
    }
}

/// In one database, Tenantry runs work as a tenant that it deleted, and the work writes a media
/// item and its file of the deleted tenant. `tests/lifecycle.rs` of the adapter has the fault, and
/// its README says so in its limits. With a database for each tenant, the work runs too, and finds
/// no connection to the tenant's database, so it writes no file. This test fails once Tenantry
/// refuses the work: then change the scenario of the model, and the limit.
#[laravel::test]
async fn work_as_a_deleted_tenant_writes_its_media_in_one_database_alone() {
    for mode in MODES {
        let deployment = Deployment::new("ml_late", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                tenants::delete(tenant_id("acme")).await?;

                let late = run(tenant_id("acme"), || add("late.txt")).await;

                let in_central = central(rows).await?;
                if mode == Mode::OneDatabase {
                    let late = late?;
                    assert!(exists(&late.original_path).await?);
                    assert_eq!(in_central, [row("acme", "late.txt")]);
                } else {
                    let error = late.expect_err("the work finds no database");
                    assert!(error.to_string().contains("tenant_acme"), "{error}");
                    assert!(!deployment.disk().join("tenants/acme").exists());
                    assert_eq!(in_central, []);
                }
                Ok(())
            })
            .await;
    }
}

/// With a database for each tenant, a key names a row of each tenant's database. A media item
/// that one tenant read reaches no media item of another: its key finds the other tenant's own
/// item of that key, or none.
#[laravel::test]
async fn a_media_item_that_one_tenant_read_reaches_no_item_of_another() {
    for mode in MODES {
        let deployment = Deployment::new("ml_keys", mode);
        deployment
            .run(deployment.app(|app| app), async || {
                create_acme_and_globex().await?;
                run(tenant_id("globex"), || add("globex.txt")).await?;
                let mut acme = run(tenant_id("acme"), || add("acme.txt")).await?;

                let (found, saved) = run(tenant_id("globex"), || async {
                    let library = library().await?;
                    let found = library
                        .find(acme.id)
                        .await
                        .ok()
                        .map(|media| media.file_name);
                    acme.name = "renamed".to_owned();
                    let saved = library.save(&mut acme).await.is_ok();
                    Ok::<_, laravel::Error>((found, saved))
                })
                .await?;

                assert_ne!(found.as_deref(), Some("acme.txt"));
                assert!(!saved);
                let in_acme = run(tenant_id("acme"), || async {
                    Ok::<_, laravel::Error>(library().await?.find(acme.id).await?.name)
                })
                .await?;
                assert_eq!(in_acme, "acme");
                assert_eq!(
                    run(tenant_id("globex"), names).await?,
                    named(&["globex.txt"])
                );
                Ok(())
            })
            .await;
    }
}

/// Spatie's job `CleanupMedia` carries the media item's paths, and reads no row. So a worker runs
/// it outside every tenant, and it deletes the files in the tenant's directory.
#[laravel::test]
async fn spatie_s_cleanup_job_deletes_a_tenant_s_files_outside_the_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("ml_cleanups", mode);
        let app = deployment.app(on_a_queue);
        let worker = app.clone();
        deployment
            .run(app, async || {
                create_acme_and_globex().await?;
                let added = run(tenant_id("acme"), || add("acme.txt")).await?;
                run(tenant_id("acme"), || async {
                    library().await?.delete_media(added.id).await?;
                    Ok::<_, laravel::Error>(())
                })
                .await?;
                assert!(exists(&added.original_path).await?);

                work(&worker).await;

                assert!(!exists(&added.original_path).await?);
                assert_eq!(run(tenant_id("acme"), names).await?, named(&[]));
                assert_eq!(central(async || count("jobs").await).await?, 0);
                Ok(())
            })
            .await;
    }
}
