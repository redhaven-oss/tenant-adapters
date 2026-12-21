//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant_contract::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use laravel::model::update;
use redhaven_tenant_contract::{Current, Tenancy};
use redhaven_tenant_spatie_tags::{HasTenantTags, TenantTag, TenantTagQuery, TenantTags};
use spatie_tags::spatie_translatable::{HasTranslations, Translatable, json};
use spatie_tags::{TagModel, TagQuery, Taggable, Tags};

redhaven_tenant_contract::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Runs `work` in the tenant `id`.
async fn in_tenant<T>(
    id: &str,
    work: impl Future<Output = laravel::Result<T>>,
) -> laravel::Result<T> {
    redhaven_tenant_contract::enter(tenant(id), work).await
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

/// The titles of the posts of `query`, in the order of their keys.
async fn titles<M>(query: laravel::db::Builder<M>) -> laravel::Result<Vec<String>>
where
    M: laravel::model::Model + HasTitle,
{
    let posts = query.order_by("posts.id").get().await?;
    Ok(posts.iter().map(HasTitle::title).collect())
}

trait HasTitle {
    fn title(&self) -> String;
}

impl HasTitle for Post {
    fn title(&self) -> String {
        self.title.clone()
    }
}

impl HasTitle for PlainPost {
    fn title(&self) -> String {
        self.title.clone()
    }
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn the_tenancy_package_finds_the_tags_and_their_tenant_column() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert_eq!(tables, [("tags", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn two_tenants_each_have_their_own_tag_of_the_same_name() -> laravel::Result<()> {
    let acme = in_tenant("acme", tag("Rust")).await?;
    let globex = in_tenant("globex", tag("Rust")).await?;
    let again = in_tenant("acme", tag("rust")).await?;

    assert_ne!(acme.id, globex.id);
    assert_eq!(again.id, acme.id, "the slug finds the tenant's own tag");
    assert_eq!(rows().await?, [row("acme", "Rust"), row("globex", "Rust")]);
    let found = in_tenant("globex", tags().find("Rust", None)).await?;
    assert_eq!(found.map(|tag| tag.id), Some(globex.id));
    let listed = in_tenant("acme", async { Tags::<TenantTag>::ordered().get().await }).await?;
    assert_eq!(
        listed.iter().map(|tag| tag.id).collect::<Vec<_>>(),
        [acme.id]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn two_tenants_whose_ids_differ_in_case_have_their_own_tags() -> laravel::Result<()> {
    in_tenant("acme", tag("lower")).await?;
    in_tenant("Acme", tag("upper")).await?;

    let lower = in_tenant("acme", async { Tags::<TenantTag>::ordered().get().await }).await?;
    let upper = in_tenant("Acme", async { Tags::<TenantTag>::ordered().get().await }).await?;

    assert_eq!(
        (names(&lower), names(&upper)),
        (vec!["lower".to_owned()], vec!["upper".to_owned()])
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn each_tenant_s_tags_have_an_order_of_their_own() -> laravel::Result<()> {
    let acme = in_tenant("acme", async { Ok(vec![tag("a").await?, tag("b").await?]) }).await?;
    let globex = in_tenant("globex", tag("c")).await?;

    let places: Vec<_> = acme.iter().map(|tag| tag.order_column).collect();
    assert_eq!(places, [Some(1), Some(2)]);
    assert_eq!(
        globex.order_column,
        Some(1),
        "Spatie alone gives it the place 3"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn central_has_the_tags_of_no_tenant() -> laravel::Result<()> {
    redhaven_tenant_contract::enter(Current::Central, tag("platform")).await?;
    in_tenant("acme", tag("acme")).await?;

    assert_eq!(rows().await?, [row("", "platform"), row("acme", "acme")]);
    let central = redhaven_tenant_contract::enter(Current::Central, async {
        Tags::<TenantTag>::ordered().get().await
    })
    .await?;
    assert_eq!(names(&central), ["platform"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn outside_every_scope_each_write_is_refused_and_each_read_finds_nothing()
-> laravel::Result<()> {
    let acme = in_tenant("acme", tag("acme")).await?;
    let post = post("one").await?;

    let create =
        redhaven_tenant_contract::enter(Current::Outside, tags().find_or_create("new", None)).await;
    let types = redhaven_tenant_contract::enter(Current::Outside, TenantTag::types()).await;
    let order =
        redhaven_tenant_contract::enter(Current::Outside, TenantTag::set_order(&[acme.id])).await;
    let attach = redhaven_tenant_contract::enter(
        Current::Outside,
        post.tenant_taggable().attach(&[acme.id]),
    )
    .await;
    let has =
        redhaven_tenant_contract::enter(Current::Outside, post.tenant_taggable().has_tag(acme.id))
            .await;
    let detach =
        redhaven_tenant_contract::enter(Current::Outside, post.tenant_taggable().detach_all())
            .await;

    assert!(is_outside(&create.expect_err("a create is refused")));
    assert!(is_outside(&types.expect_err("a list of types is refused")));
    assert!(is_outside(&order.expect_err("an order is refused")));
    assert!(is_outside(&attach.expect_err("an attach is refused")));
    assert!(is_outside(&has.expect_err("a check is refused")));
    assert!(is_outside(&detach.expect_err("a detach is refused")));
    let found =
        redhaven_tenant_contract::enter(Current::Outside, tags().find("acme", None)).await?;
    assert!(found.is_none());
    let listed = redhaven_tenant_contract::enter(Current::Outside, async {
        Tags::<TenantTag>::ordered().get().await
    })
    .await?;
    assert!(listed.is_empty());
    assert_eq!(rows().await?, [row("acme", "acme")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_has_1_to_63_characters() -> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = in_tenant(&id, tag("invalid"))
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), AdapterError::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
    }
    in_tenant(&"ä".repeat(63), tag("longest")).await?;
    assert_eq!(count("tags").await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tag_of_one_tenant_is_neither_renamed_nor_deleted_in_another() -> laravel::Result<()> {
    let mut acme = in_tenant("acme", tag("Rust")).await?;

    let renamed = in_tenant("globex", tags().rename(&mut acme, "Go")).await;
    let deleted = in_tenant("globex", acme.clone().delete()).await;

    assert!(matches!(
        adapter(&renamed.expect_err("a rename is refused")),
        AdapterError::OtherTenant
    ));
    assert!(matches!(
        adapter(&deleted.expect_err("a delete is refused")),
        AdapterError::OtherTenant
    ));
    assert_eq!(rows().await?, [row("acme", "Rust")]);
    in_tenant("acme", tags().rename(&mut acme, "Rust lang")).await?;
    assert_eq!(acme.slug.0["en"], "rust-lang");
    in_tenant("acme", acme.clone().delete()).await?;
    assert_eq!(count("tags").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_update_that_moves_a_tag_to_another_tenant_is_refused() -> laravel::Result<()> {
    let mut acme = in_tenant("acme", tag("Rust")).await?;

    let moved = in_tenant("acme", async {
        update!(acme {
            tenant_id: "globex"
        })
        .await
    })
    .await;

    assert!(matches!(
        adapter(&moved.expect_err("a move is refused")),
        AdapterError::OtherTenant
    ));
    assert_eq!(rows().await?, [row("acme", "Rust")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_model_s_tags_are_only_the_tags_of_the_work_s_tenant() -> laravel::Result<()> {
    let one = post("one").await?;
    let acme = in_tenant("acme", tag("acme")).await?;
    let globex = in_tenant("globex", tag("globex")).await?;

    let mixed = in_tenant("acme", one.tenant_taggable().attach(&[acme.id, globex.id])).await;
    assert!(matches!(
        spatie(&mixed.expect_err("a tag of another tenant")),
        spatie_tags::Error::UnknownTag
    ));
    assert_eq!(count("taggables").await?, 0, "the attach writes nothing");

    in_tenant("acme", one.tenant_taggable().attach(&[acme.id, acme.id])).await?;
    let (listed, has_own, has_other) = in_tenant("acme", async {
        Ok((
            one.tenant_taggable().tags().get().await?,
            one.tenant_taggable().has_tag(acme.id).await?,
            one.tenant_taggable().has_tag(globex.id).await?,
        ))
    })
    .await?;

    assert_eq!(names(&listed), ["acme"]);
    assert!(has_own);
    assert!(!has_other);
    let in_globex = in_tenant("globex", one.tenant_taggable().tags().get()).await?;
    assert!(in_globex.is_empty());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_taggable_attaches_a_tag_of_another_tenant() -> laravel::Result<()> {
    let one = post("one").await?;
    let globex = in_tenant("globex", tag("globex")).await?;

    in_tenant(
        "acme",
        Box::pin(Taggable::<TenantTag>::for_model("post", one.id).attach(&[globex.id])),
    )
    .await?;

    assert_eq!(
        assignments().await?,
        [assignment("globex", "globex", one.id)]
    );
    let listed = in_tenant("acme", one.tenant_taggable().tags().get()).await?;
    assert!(listed.is_empty(), "the crate reads the tenant's tags alone");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_sync_and_a_detach_keep_the_model_s_tags_of_the_other_tenants() -> laravel::Result<()> {
    let one = post("one").await?;
    for id in ["acme", "globex"] {
        in_tenant(id, async {
            let a = tag(&format!("{id} a")).await?;
            let b = tag(&format!("{id} b")).await?;
            one.tenant_taggable().attach(&[a.id, b.id]).await
        })
        .await?;
    }

    let kept = in_tenant("acme", async {
        let b = tag("acme b").await?;
        one.tenant_taggable().sync(&[b.id]).await?;
        one.tenant_taggable().tags().get().await
    })
    .await?;
    let detached = in_tenant("globex", one.tenant_taggable().detach_all()).await?;

    assert_eq!(names(&kept), ["acme b"]);
    assert_eq!(detached, 2);
    assert_eq!(assignments().await?, [assignment("acme", "acme b", one.id)]);
    in_tenant("acme", one.tenant_taggable().sync(&[])).await?;
    assert_eq!(count("taggables").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_sync_of_a_type_replaces_the_tags_of_that_type_alone() -> laravel::Result<()> {
    let one = post("one").await?;
    in_tenant("globex", async {
        let red = tags().find_or_create("red", Some("color")).await?;
        one.tenant_taggable().attach(&[red.id]).await
    })
    .await?;

    let (listed, mismatch) = in_tenant("acme", async {
        let red = tags().find_or_create("red", Some("color")).await?;
        let blue = tags().find_or_create("blue", Some("color")).await?;
        let large = tags().find_or_create("large", Some("size")).await?;
        one.tenant_taggable().attach(&[red.id, large.id]).await?;
        one.tenant_taggable()
            .sync_with_type(&[blue.id], Some("color"))
            .await?;
        let mismatch = one
            .tenant_taggable()
            .sync_with_type(&[large.id], Some("color"))
            .await;
        Ok((one.tenant_taggable().tags().get().await?, mismatch))
    })
    .await?;

    assert_eq!(names(&listed), ["blue", "large"]);
    assert!(matches!(
        spatie(&mismatch.expect_err("a tag of another type")),
        spatie_tags::Error::TypeMismatch
    ));
    assert_eq!(
        assignments().await?,
        [
            assignment("acme", "blue", one.id),
            assignment("acme", "large", one.id),
            assignment("globex", "red", one.id),
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_writes_of_names_find_or_create_the_tags_of_the_work_s_tenant() -> laravel::Result<()> {
    let one = post("one").await?;
    in_tenant("globex", tag("rust")).await?;

    let seen = in_tenant("acme", async {
        let tags = tags();
        let taggable = one.tenant_taggable();
        let attached = taggable
            .attach_names(&tags, &["Rust", "Go", "Rust"], None)
            .await?;
        let synced = taggable.sync_names(&tags, &["Go", "Zig"], None).await?;
        let typed = taggable
            .sync_names_with_type(&tags, &["red"], Some("color"))
            .await?;
        let detached = taggable.detach_names(&tags, &["Zig", "Rust"], None).await?;
        let has = (
            taggable.has_name(&tags, "red", Some("color")).await?,
            taggable.has_name(&tags, "Zig", None).await?,
        );
        let translated = taggable.translated(&tags).await?;
        Ok((
            names(&attached),
            names(&synced),
            names(&typed),
            detached,
            has,
            translated
                .iter()
                .map(|tag| tag.slug_translated.clone())
                .collect::<Vec<_>>(),
        ))
    })
    .await?;

    assert_eq!(seen.0, ["Rust", "Go"]);
    assert_eq!(seen.1, ["Go", "Zig"]);
    assert_eq!(seen.2, ["red"]);
    assert_eq!(seen.3, 1);
    assert_eq!(seen.4, (true, false));
    assert_eq!(seen.5, [Some("go".to_owned()), Some("red".to_owned())]);
    assert_eq!(
        rows().await?,
        [
            row("acme", "Go"),
            row("acme", "Rust"),
            row("acme", "Zig"),
            row("acme", "red"),
            row("globex", "rust"),
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tag_s_translations_are_its_names_and_its_slugs() -> laravel::Result<()> {
    let names = json!({ "en": "Rust", "fr": "Rouille" });
    let mut created = in_tenant("acme", tags().create(names, None)).await?;

    let settings = Translatable::default();
    let translations = created.translations(&settings);

    let name = translations.get_translation_without_fallback("name", "fr")?;
    let slug = translations.get_translation_without_fallback("slug", "en")?;
    assert_eq!((name, slug), (json!("Rouille"), json!("rust")));
    assert_eq!(translations.get_translated_locales("name")?, ["en", "fr"]);
    Ok(())
}

/// Two posts: the first has acme's tag `rust`, the second globex's tag `red` of the type `color`.
async fn two_tagged_posts() -> laravel::Result<(i64, i64)> {
    let one = post("one").await?;
    let two = post("two").await?;
    in_tenant("acme", async {
        let rust = tag("rust").await?;
        one.tenant_taggable().attach(&[rust.id]).await
    })
    .await?;
    let red = in_tenant("globex", async {
        let red = tags().find_or_create("red", Some("color")).await?;
        two.tenant_taggable().attach(&[red.id]).await?;
        Ok(red)
    })
    .await?;
    Ok((one.id, red.id))
}

#[laravel::test(app = common::create)]
async fn the_filters_of_a_query_read_the_tags_of_the_work_s_tenant_alone() -> laravel::Result<()> {
    let (_, red) = two_tagged_posts().await?;

    let seen = in_tenant("acme", async {
        let tags = tags();
        let rust = tags.find("rust", None).await?.expect("acme's tag").id;
        Ok(vec![
            titles(TenantTagQuery::with_any_tags(Post::query(), &[rust, red])).await?,
            titles(TenantTagQuery::with_all_tags(Post::query(), &[rust])).await?,
            titles(TenantTagQuery::with_any_tags(Post::query(), &[red])).await?,
            titles(TenantTagQuery::without_tags(Post::query(), &[red])).await?,
            titles(TenantTagQuery::with_any_tag_types(
                Post::query(),
                &["color"],
            ))
            .await?,
            titles(TenantTagQuery::with_any_tag_names(
                Post::query(),
                &tags,
                &["rust"],
                None,
            ))
            .await?,
            titles(TenantTagQuery::with_all_tag_names(
                Post::query(),
                &tags,
                &["rust"],
                None,
            ))
            .await?,
            titles(TenantTagQuery::without_tag_names(
                Post::query(),
                &tags,
                &["rust"],
                None,
            ))
            .await?,
            titles(TenantTagQuery::with_any_tag_names_of_any_type(
                Post::query(),
                &tags,
                &["red", "rust"],
            ))
            .await?,
            titles(TenantTagQuery::with_all_tag_names_of_any_type(
                Post::query(),
                &tags,
                &["rust"],
            ))
            .await?,
        ])
    })
    .await?;

    let one = texts(&["one"]);
    let both = texts(&["one", "two"]);
    let none: Vec<String> = Vec::new();
    assert_eq!(
        seen,
        [
            one.clone(),
            one.clone(),
            none.clone(),
            both,
            none,
            one.clone(),
            one.clone(),
            texts(&["two"]),
            one.clone(),
            one,
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_filters_by_ids_and_by_types_read_the_assignments_of_each_tenant()
-> laravel::Result<()> {
    let (_, red) = two_tagged_posts().await?;

    let (by_id, by_type) = in_tenant("acme", async {
        Ok((
            titles(TagQuery::with_any_tags(PlainPost::query(), &[red])).await?,
            titles(TagQuery::with_any_tag_types(PlainPost::query(), &["color"])).await?,
        ))
    })
    .await?;

    assert_eq!(by_id, ["two"]);
    assert_eq!(by_type, ["two"]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn each_tenant_lists_and_orders_its_own_tags() -> laravel::Result<()> {
    let globex = in_tenant("globex", tags().find_or_create("large", Some("size"))).await?;
    let (types, refused, ordered) = in_tenant("acme", async {
        let a = tags().find_or_create("a", Some("color")).await?;
        let b = tag("b").await?;
        let refused = TenantTag::set_order(&[b.id, globex.id]).await;
        TenantTag::set_order(&[b.id, a.id]).await?;
        let ordered = Tags::<TenantTag>::ordered().get().await?;
        Ok((TenantTag::types().await?, refused, ordered))
    })
    .await?;

    assert_eq!(types, ["color"]);
    assert!(matches!(
        spatie(&refused.expect_err("a tag of another tenant")),
        spatie_tags::Error::UnknownTag
    ));
    assert_eq!(names(&ordered), ["b", "a"]);
    let twice = in_tenant("acme", TenantTag::set_order(&[globex.id, globex.id])).await;
    assert!(matches!(
        spatie(&twice.expect_err("an ID twice")),
        spatie_tags::Error::InvalidOrder
    ));
    let unmoved = in_tenant("globex", async { Tags::<TenantTag>::ordered().get().await }).await?;
    assert_eq!(
        unmoved
            .iter()
            .map(|tag| tag.order_column)
            .collect::<Vec<_>>(),
        [Some(1)]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_types_and_order_reach_the_tags_of_each_tenant() -> laravel::Result<()> {
    let globex = in_tenant("globex", tags().find_or_create("large", Some("size"))).await?;
    let a = in_tenant("acme", tags().find_or_create("a", Some("color"))).await?;

    let types = in_tenant("acme", TenantTags::types()).await?;
    in_tenant("acme", TenantTags::set_order(&[a.id, globex.id])).await?;

    assert_eq!(types, ["color", "size"]);
    let moved = in_tenant("globex", async { Tags::<TenantTag>::ordered().get().await }).await?;
    assert_eq!(
        moved.iter().map(|tag| tag.order_column).collect::<Vec<_>>(),
        [Some(2)]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_tenant_s_rows_removes_its_tags_and_their_assignments() -> laravel::Result<()> {
    let one = post("one").await?;
    for id in ["acme", "globex"] {
        in_tenant(id, async {
            let rust = tag("rust").await?;
            one.tenant_taggable().attach(&[rust.id]).await
        })
        .await?;
    }

    delete_tenant("acme").await?;

    assert_eq!(rows().await?, [row("globex", "rust")]);
    assert_eq!(assignments().await?, [assignment("globex", "rust", one.id)]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_listener_takes_each_tag_from_a_deleted_model() -> laravel::Result<()> {
    let one = post("one").await?;
    let two = post("two").await?;
    in_tenant("acme", async {
        let rust = tag("rust").await?;
        one.tenant_taggable().attach(&[rust.id]).await?;
        two.tenant_taggable().attach(&[rust.id]).await
    })
    .await?;

    in_tenant("acme", one.delete()).await?;

    assert_eq!(assignments().await?, [assignment("acme", "rust", two.id)]);
    assert_eq!(rows().await?, [row("acme", "rust")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_query_of_the_tag_model_is_the_tenant_s_and_the_framework_s_is_every_tenant_s()
-> laravel::Result<()> {
    in_tenant("acme", tag("acme")).await?;
    in_tenant("globex", tag("globex")).await?;

    let (scoped, every) = in_tenant("acme", async {
        Ok((
            <TenantTag as TagModel>::query().get().await?,
            TenantTag::query().get().await?,
        ))
    })
    .await?;

    assert_eq!(names(&scoped), ["acme"]);
    assert_eq!(every.len(), 2);
    Ok(())
}
