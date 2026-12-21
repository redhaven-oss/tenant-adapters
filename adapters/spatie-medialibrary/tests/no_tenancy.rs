//! A program without a tenancy package, as most applications are. No crate of this test binary
//! submits a `Tenancy`. The binary enters a tenant itself, as no tenancy package would.

mod common;

use common::*;
use laravel::db;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::Current;
use spatie_medialibrary::{Media, MediaLibrary};

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

#[test]
fn the_program_has_no_tenancy_package_and_still_names_the_tenant_tables() {
    let mut tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();
    tables.sort_unstable();

    assert!(redhaven_tenant_contract::tenancy().is_none());
    assert_eq!(
        tables,
        [("media", "tenant_id"), ("temporary_uploads", "tenant_id")]
    );
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_only_work_in_a_tenant_has_a_tenant() -> laravel::Result<()> {
    let mut paths = Vec::new();
    for (scope, name) in [
        (tenant("acme"), "acme.txt"),
        (Current::Central, "central.txt"),
        (Current::Outside, "outside.txt"),
    ] {
        let media = redhaven_tenant_contract::enter(scope, add(1, name)).await?;
        paths.push(media.original_path.starts_with("tenants/acme/"));
    }

    assert_eq!(paths, [true, false, false]);
    assert_eq!(
        rows().await?,
        [
            row("", "central.txt"),
            row("", "outside.txt"),
            row("acme", "acme.txt")
        ]
    );
    let seen = [
        redhaven_tenant_contract::enter(tenant("acme"), names(1)).await?,
        redhaven_tenant_contract::enter(Current::Central, names(1)).await?,
        redhaven_tenant_contract::enter(Current::Outside, names(1)).await?,
    ];
    let none = vec!["central.txt".to_owned(), "outside.txt".to_owned()];
    assert_eq!(seen, [vec!["acme.txt".to_owned()], none.clone(), none]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_a_tenant_s_id_still_has_1_to_63_characters()
-> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = redhaven_tenant_contract::enter(tenant(&id), add(1, "invalid.txt"))
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), AdapterError::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
    }
    assert_eq!(count("media").await?, 0);
    Ok(())
}

/// A media item as text: the parts that two runs of the same work share. Its key counts from
/// `first`, the key of the run's first item, because a sequence of PostgreSQL keeps its value
/// after the test's transaction. Its path names its key and its UUID, which is new in each run.
fn seen(media: &Media, first: i64) -> String {
    let key = media.id - first + 1;
    let path = media
        .original_path
        .replace(&media.uuid.to_string(), "<uuid>")
        .replacen(&media.id.to_string(), &key.to_string(), 1);
    format!(
        "{key} {} {} {} {} {path}",
        media.owner.kind, media.collection_name, media.file_name, media.order_column
    )
}

/// The same work through the application's library: what each step returns, as text.
async fn script() -> spatie_medialibrary::Result<Vec<String>> {
    let library = media_library().await?;
    let mut seen_by = Vec::new();
    let mut note = |what: String| seen_by.push(what);
    let first = add(1, "first.txt").await?;
    let second = add(1, "second.txt").await?;
    let other = add(2, "other.txt").await?;
    let seen = |media: &Media| seen(media, first.id);
    for media in [&first, &second, &other] {
        note(seen(media));
        note(format!("{:?}", exists(&media.original_path).await?));
    }
    let owners = [article(1), article(2), article(3)];
    for media in library.get_media_for_owners(&owners, "photos").await? {
        note(format!("{:?}", media.iter().map(seen).collect::<Vec<_>>()));
    }
    let mut found = library.find(second.id).await?;
    "renamed".clone_into(&mut found.name);
    library.save(&mut found).await?;
    note(format!("{} {}", found.name, found.revision));
    note(format!(
        "{:?}",
        String::from_utf8(library.download(&found, "").await?.bytes)
    ));
    Box::pin(library.set_new_order(&article(1), &[second.id, first.id], 1)).await?;
    let ordered = library.get_media(&article(1), "photos").await?;
    note(format!(
        "{:?}",
        ordered.iter().map(seen).collect::<Vec<_>>()
    ));
    library.delete_media(first.id).await?;
    note(format!(
        "{:?}",
        library
            .find(first.id)
            .await
            .err()
            .map(|e| e.to_string().replace(&first.id.to_string(), "1"))
    ));
    note(format!("{:?}", exists(&first.original_path).await?));
    note(format!("{:?}", library.has_media(&article(1), "*").await?));
    Box::pin(library.clear_media_collection(&article(2), "photos")).await?;
    note(format!(
        "{:?}",
        library.has_media(&article(2), "photos").await?
    ));
    note(format!("{:?}", exists(&other.original_path).await?));
    Ok(seen_by)
}

/// An application with Spatie alone: its provider runs its migrations, and its library has its
/// repository and its paths.
fn with_spatie_alone() -> Application {
    base(disk())
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider());
        })
        .with_services(|services| {
            services.instance(MediaLibrary::new());
        })
        .refresh_database()
        .create()
}

/// An application that ran Spatie's migrations, then added the tenant columns.
fn with_spatie_s_migrations() -> Application {
    base(disk())
        .with_migrations(spatie_migrations())
        .with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider());
        })
        .with_services(|services| {
            services.instance(library());
        })
        .refresh_database()
        .create()
}

#[laravel::test(app = with_spatie_alone)]
async fn spatie_alone_does_the_work_of_the_script() -> laravel::Result<()> {
    assert_eq!(Box::pin(script()).await?, expected());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_the_crate_does_the_work_of_spatie_alone() -> laravel::Result<()>
{
    let outside = Box::pin(script()).await?;
    db::table("media").delete().await?;
    let in_central = Box::pin(redhaven_tenant_contract::enter(Current::Central, script())).await?;

    assert_eq!(outside, expected());
    assert_eq!(in_central, expected());
    Ok(())
}

#[laravel::test(app = with_spatie_s_migrations)]
async fn the_tenant_columns_on_spatie_s_tables_do_the_work_of_spatie_alone() -> laravel::Result<()>
{
    assert_eq!(Box::pin(script()).await?, expected());
    Ok(())
}

/// What the script sees with Spatie alone.
fn expected() -> Vec<String> {
    let [first, second, other] = [1, 2, 3];
    let item = |id: i64, name: &str, order: i64| {
        format!("{id} article photos {name} {order} {id}/<uuid>/{name}")
    };
    vec![
        item(first, "first.txt", 1),
        "true".to_owned(),
        item(second, "second.txt", 2),
        "true".to_owned(),
        item(other, "other.txt", 1),
        "true".to_owned(),
        format!(
            "{:?}",
            [item(first, "first.txt", 1), item(second, "second.txt", 2)]
        ),
        format!("{:?}", [item(other, "other.txt", 1)]),
        "[]".to_owned(),
        "renamed 1".to_owned(),
        r#"Ok("second.txt")"#.to_owned(),
        format!(
            "{:?}",
            [item(second, "second.txt", 1), item(first, "first.txt", 2)]
        ),
        format!("Some(\"media {first} does not exist\")"),
        "false".to_owned(),
        "true".to_owned(),
        "false".to_owned(),
        "false".to_owned(),
    ]
}
