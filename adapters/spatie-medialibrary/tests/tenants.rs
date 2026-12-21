//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant_contract::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use redhaven_tenant_contract::{Current, Tenancy};
use redhaven_tenant_spatie_medialibrary::{
    Error, TenantPathGenerator, TenantRepository, TenantTemporaryUpload,
};
use spatie_medialibrary::Repository;
use spatie_medialibrary::uploads::{MediaRequestItem, TemporaryUploads, UploadRules};
use spatie_medialibrary::{DefaultPathGenerator, PathGenerator};

redhaven_tenant_contract::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Adds the file `name` to the article `1`, with the work in `scope`.
async fn add_in(
    scope: Current,
    name: &str,
) -> spatie_medialibrary::Result<spatie_medialibrary::Media> {
    redhaven_tenant_contract::enter(scope, add(1, name)).await
}

/// The file names of the article `1`'s media, with the work in `scope`.
async fn names_in(scope: Current) -> spatie_medialibrary::Result<Vec<String>> {
    redhaven_tenant_contract::enter(scope, names(1)).await
}

/// Deletes the rows of the tenant `id` from each tenant table, as a tenancy package does on
/// `tenants::delete`.
async fn delete_tenant(id: &str) -> laravel::Result<()> {
    for table in redhaven_tenant_contract::tenant_tables() {
        db::table(table.table())
            .filter(db::col(table.column()).eq(id))
            .delete()
            .await?;
    }
    Ok(())
}

/// Spatie's temporary uploads of the application's library, in the crate's table. A text file has
/// no preview.
async fn uploads() -> laravel::Result<TemporaryUploads<TenantTemporaryUpload>> {
    let mut uploads = TemporaryUploads::new((*media_library().await?).clone())?;
    uploads.preview = None;
    Ok(uploads)
}

/// The tenant and the session of each row of `temporary_uploads`, in order.
async fn upload_rows() -> laravel::Result<Vec<(String, String)>> {
    db::table("temporary_uploads")
        .select(["tenant_id", "session_id"])
        .order_by("tenant_id")
        .order_by("session_id")
        .get()
        .await
}

fn names_of(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[test]
fn the_tenancy_package_finds_media_and_temporary_uploads_and_their_tenant_column() {
    let mut tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();
    tables.sort_unstable();

    assert_eq!(
        redhaven_tenant_contract::tenancy().map(Tenancy::name),
        Some("tenant-adapters-tests")
    );
    assert_eq!(
        tables,
        [("media", "tenant_id"), ("temporary_uploads", "tenant_id")]
    );
}

#[laravel::test(app = common::create)]
async fn two_tenants_each_have_the_media_of_one_owner() -> laravel::Result<()> {
    add_in(tenant("acme"), "acme.txt").await?;
    add_in(tenant("globex"), "globex.txt").await?;
    add_in(Current::Central, "central.txt").await?;

    assert_eq!(names_in(tenant("acme")).await?, names_of(&["acme.txt"]));
    assert_eq!(names_in(tenant("globex")).await?, names_of(&["globex.txt"]));
    assert_eq!(
        names_in(Current::Central).await?,
        names_of(&["central.txt"])
    );
    assert_eq!(names_in(tenant("initech")).await?, names_of(&[]));
    assert_eq!(
        rows().await?,
        [
            row("", "central.txt"),
            row("acme", "acme.txt"),
            row("globex", "globex.txt")
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn each_file_of_a_tenant_is_in_the_tenant_s_directory() -> laravel::Result<()> {
    let acme = add_in(tenant("acme"), "acme.txt").await?;
    let central = add_in(Current::Central, "central.txt").await?;

    assert!(
        acme.original_path
            .starts_with(&format!("tenants/acme/{}/", acme.id)),
        "{}",
        acme.original_path
    );
    assert!(
        central
            .original_path
            .starts_with(&format!("{}/", central.id)),
        "{}",
        central.original_path
    );
    assert!(exists(&acme.original_path).await?);
    assert!(exists(&central.original_path).await?);
    let bytes = redhaven_tenant_contract::enter(tenant("acme"), async {
        let library = media_library().await?;
        let media = library.find(acme.id).await?;
        Ok::<_, spatie_medialibrary::Error>(library.download(&media, "").await?.bytes)
    })
    .await?;
    assert_eq!(bytes, b"acme.txt");
    Ok(())
}

/// Spatie puts a media item's conversions and its responsive images in directories of their own.
/// Each is in the tenant's directory.
#[laravel::test(app = common::create)]
async fn each_directory_of_a_tenant_s_media_item_is_in_the_tenant_s_directory()
-> laravel::Result<()> {
    let acme = add_in(tenant("acme"), "acme.txt").await?;
    let central = add_in(Current::Central, "central.txt").await?;
    let paths = TenantPathGenerator(DefaultPathGenerator::default());

    let in_acme = redhaven_tenant_contract::enter(tenant("acme"), async {
        [
            paths.directory(&acme),
            paths.conversions_directory(&acme),
            paths.responsive_directory(&acme),
        ]
    })
    .await;
    let in_central = redhaven_tenant_contract::enter(Current::Central, async {
        [
            paths.directory(&central),
            paths.conversions_directory(&central),
            paths.responsive_directory(&central),
        ]
    })
    .await;

    let spatie = DefaultPathGenerator::default();
    assert_eq!(
        in_acme,
        [
            format!("tenants/acme/{}", spatie.directory(&acme)),
            format!("tenants/acme/{}", spatie.conversions_directory(&acme)),
            format!("tenants/acme/{}", spatie.responsive_directory(&acme)),
        ]
    );
    assert_eq!(
        in_central,
        [
            spatie.directory(&central),
            spatie.conversions_directory(&central),
            spatie.responsive_directory(&central),
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_never_reaches_a_media_item_of_another_by_its_key() -> laravel::Result<()> {
    let acme = add_in(tenant("acme"), "acme.txt").await?;

    let (found, deleted, page, many) = redhaven_tenant_contract::enter(tenant("globex"), async {
        let library = media_library().await?;
        let owners = [article(1), article(2)];
        Ok::<_, spatie_medialibrary::Error>((
            library.find(acme.id).await.err(),
            library.delete_media(acme.id).await.err(),
            TenantRepository.page(0).await?,
            TenantRepository.get_many(&owners, "*").await?,
        ))
    })
    .await?;

    for error in [found, deleted] {
        let error = error.expect("the media item is of another tenant");
        assert!(
            matches!(error, spatie_medialibrary::Error::NotFound(id) if id == acme.id),
            "{error}"
        );
    }
    assert_eq!(page, Vec::new());
    assert_eq!(many, Vec::new());
    assert_eq!(rows().await?, [row("acme", "acme.txt")]);
    assert!(exists(&acme.original_path).await?);
    let page = redhaven_tenant_contract::enter(tenant("acme"), TenantRepository.page(0)).await?;
    assert_eq!(
        page.into_iter().map(|media| media.id).collect::<Vec<_>>(),
        [acme.id]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_media_item_that_one_tenant_read_is_never_saved_in_another() -> laravel::Result<()> {
    let mut acme = add_in(tenant("acme"), "acme.txt").await?;
    acme.name = "renamed".to_owned();

    let saved = redhaven_tenant_contract::enter(tenant("globex"), async {
        media_library().await?.save(&mut acme).await
    })
    .await;
    let updated = redhaven_tenant_contract::enter(tenant("globex"), async {
        let mut next = acme.clone();
        next.revision += 1;
        TenantRepository.update(&next, acme.revision).await
    })
    .await?;

    let error = saved.expect_err("the media item is of another tenant");
    assert!(
        matches!(error, spatie_medialibrary::Error::NotFound(id) if id == acme.id),
        "{error}"
    );
    assert_eq!(updated, 0);
    let name = redhaven_tenant_contract::enter(tenant("acme"), async {
        Ok::<_, spatie_medialibrary::Error>(media_library().await?.find(acme.id).await?.name)
    })
    .await?;
    assert_eq!(name, "acme");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn central_has_the_media_of_no_tenant() -> laravel::Result<()> {
    add_in(Current::Central, "central.txt").await?;
    add_in(tenant("acme"), "acme.txt").await?;

    assert_eq!(
        names_in(Current::Central).await?,
        names_of(&["central.txt"])
    );
    let page = redhaven_tenant_contract::enter(Current::Central, TenantRepository.page(0)).await?;
    assert_eq!(page.len(), 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn with_a_tenancy_package_work_outside_every_scope_is_refused() -> laravel::Result<()> {
    let central = add_in(Current::Central, "central.txt").await?;

    let work = async {
        let library = media_library().await?;
        Ok::<_, laravel::Error>([
            add(1, "outside.txt").await.err(),
            library.get_media(&article(1), "photos").await.err(),
            library.find(central.id).await.err(),
            library.delete_media(central.id).await.err(),
            TenantRepository.page(0).await.err(),
        ])
    };
    let errors = redhaven_tenant_contract::enter(Current::Outside, work).await?;

    for error in errors {
        let error = error.expect("the work is refused");
        assert!(is_outside(&error), "{error}");
    }
    assert_eq!(rows().await?, [row("", "central.txt")]);
    assert!(exists(&central.original_path).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_has_1_to_63_characters() -> laravel::Result<()> {
    let longest = "a".repeat(63);
    add_in(tenant(&longest), "longest.txt").await?;

    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = add_in(tenant(&id), "invalid.txt")
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), Error::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
        let error = names_in(tenant(&id)).await.expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), Error::InvalidTenant { .. }),
            "{error}"
        );
    }
    assert_eq!(
        names_in(tenant(&longest)).await?,
        names_of(&["longest.txt"])
    );
    assert_eq!(rows().await?, [row(&longest, "longest.txt")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_names_one_directory() -> laravel::Result<()> {
    for id in [".", "..", "a/b", "../acme", "a\\b", "a\nb", "a\0b"] {
        let error = add_in(tenant(id), "unsafe.txt")
            .await
            .expect_err("the ID names no directory");
        assert!(
            matches!(adapter(&error), Error::UnsafeTenant),
            "{id:?}: {error}"
        );
        let error = names_in(tenant(id))
            .await
            .expect_err("the ID names no directory");
        assert!(
            matches!(adapter(&error), Error::UnsafeTenant),
            "{id:?}: {error}"
        );
    }
    let media = add_in(tenant("a.b-c_d"), "safe.txt").await?;

    assert!(media.original_path.starts_with("tenants/a.b-c_d/"));
    assert_eq!(rows().await?, [row("a.b-c_d", "safe.txt")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_tenant_s_rows_removes_its_media_and_uploads_and_keeps_the_others()
-> laravel::Result<()> {
    add_in(Current::Central, "central.txt").await?;
    add_in(tenant("acme"), "acme.txt").await?;
    add_in(tenant("globex"), "globex.txt").await?;
    for id in ["acme", "globex"] {
        redhaven_tenant_contract::enter(tenant(id), async {
            uploads()
                .await?
                .create(id, "upload.txt", &b"upload"[..], "")
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;
    }

    delete_tenant("acme").await?;

    assert_eq!(
        rows().await?,
        [
            row("", "central.txt"),
            row("globex", "globex.txt"),
            row("globex", "upload.txt")
        ]
    );
    assert_eq!(upload_rows().await?, [row("globex", "globex")]);
    assert_eq!(names_in(tenant("acme")).await?, names_of(&[]));
    assert_eq!(names_in(tenant("globex")).await?, names_of(&["globex.txt"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_never_reaches_a_temporary_upload_of_another() -> laravel::Result<()> {
    let upload = redhaven_tenant_contract::enter(tenant("acme"), async {
        uploads()
            .await?
            .create("session", "upload.txt", &b"upload"[..], "")
            .await
    })
    .await?;
    let item = MediaRequestItem {
        uuid: upload.uuid,
        name: "upload".to_owned(),
        order: 1,
        custom_properties: serde_json::json!({}),
    };

    let (attached, discarded) = redhaven_tenant_contract::enter(tenant("globex"), async {
        let uploads = uploads().await?;
        let rules = UploadRules::default();
        Ok::<_, laravel::Error>((
            uploads
                .attach(
                    "session",
                    &article(1),
                    "photos",
                    std::slice::from_ref(&item),
                    false,
                    &rules,
                )
                .await
                .err(),
            uploads.discard("session", upload.uuid).await.err(),
        ))
    })
    .await?;

    for error in [attached, discarded] {
        let error = error.expect("the upload is of another tenant");
        assert!(
            matches!(error, spatie_medialibrary::Error::Rejected(_)),
            "{error}"
        );
    }
    assert_eq!(upload_rows().await?, [row("acme", "session")]);
    let attached = redhaven_tenant_contract::enter(tenant("acme"), async {
        uploads()
            .await?
            .attach(
                "session",
                &article(1),
                "photos",
                &[item],
                false,
                &UploadRules::default(),
            )
            .await
    })
    .await?;
    assert_eq!(attached.len(), 1);
    assert_eq!(upload_rows().await?, []);
    assert_eq!(names_in(tenant("acme")).await?, names_of(&["upload.txt"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn outside_every_scope_no_temporary_upload_is_created_or_found() -> laravel::Result<()> {
    redhaven_tenant_contract::enter(Current::Central, async {
        uploads()
            .await?
            .create("session", "upload.txt", &b"upload"[..], "")
            .await
    })
    .await?;

    let (created, pruned) = redhaven_tenant_contract::enter(Current::Outside, async {
        let uploads = uploads().await?;
        Ok::<_, laravel::Error>((
            uploads
                .create("other", "upload.txt", &b"upload"[..], "")
                .await
                .err(),
            uploads.prune().await?,
        ))
    })
    .await?;

    let error = created.expect("the create is refused");
    assert!(is_outside(&error), "{error}");
    assert_eq!(pruned, 0);
    assert_eq!(upload_rows().await?, [row("", "session")]);
    Ok(())
}

/// MySQL and MariaDB compare text without case by default. The tenant column compares it exactly,
/// as PostgreSQL and SQLite do, so `acme` and `Acme` are two tenants.
#[laravel::test(app = common::create)]
async fn two_tenants_whose_ids_differ_in_case_have_their_own_media() -> laravel::Result<()> {
    add_in(tenant("acme"), "lower.txt").await?;
    add_in(tenant("Acme"), "upper.txt").await?;

    assert_eq!(names_in(tenant("acme")).await?, names_of(&["lower.txt"]));
    assert_eq!(names_in(tenant("Acme")).await?, names_of(&["upper.txt"]));
    assert_eq!(
        rows().await?,
        [row("Acme", "upper.txt"), row("acme", "lower.txt")]
    );
    Ok(())
}
