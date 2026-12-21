//! A program without a tenancy package, as most applications are. No crate of this test binary
//! submits a `Tenancy`. The binary enters a tenant itself, as no tenancy package would.

mod common;

use common::deployment::Deployment;
use common::*;
use laravel::db::{self, Builder};
use laravel::foundation::ApplicationBuilder;
use laravel::model::Model;
use laravel::testing::prelude::*;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_tags::{TenantTag, TenantTagQuery, TenantTaggable};
use spatie_tags::{Tag, TagModel, TagQuery, Taggable, Tags};

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");
laravel::db::migrations!(fn spatie_alone = "tests/spatie_alone");

#[test]
fn the_program_has_no_tenancy_package_and_still_names_the_tenant_tables() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert!(redhaven_tenant_contract::tenancy().is_none());
    assert_eq!(tables, [("tags", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_only_work_in_a_tenant_has_a_tenant() -> laravel::Result<()> {
    for (scope, name) in [
        (tenant("acme"), "acme"),
        (Current::Central, "central"),
        (Current::Outside, "outside"),
    ] {
        redhaven_tenant_contract::enter(scope, tag(name)).await?;
    }

    assert_eq!(
        rows().await?,
        [row("", "central"), row("", "outside"), row("acme", "acme")]
    );
    let read = || async { Tags::<TenantTag>::ordered().get().await };
    let seen = [
        names(&redhaven_tenant_contract::enter(tenant("acme"), read()).await?),
        names(&redhaven_tenant_contract::enter(Current::Central, read()).await?),
        names(&redhaven_tenant_contract::enter(Current::Outside, read()).await?),
    ];
    let none = vec!["central".to_owned(), "outside".to_owned()];
    assert_eq!(seen, [vec!["acme".to_owned()], none.clone(), none]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_a_tenant_s_id_still_has_1_to_63_characters()
-> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = redhaven_tenant_contract::enter(tenant(&id), tag("invalid"))
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), AdapterError::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
    }
    assert_eq!(count("tags").await?, 0);
    Ok(())
}

/// A tag model and its post that the script works with: Spatie's own `Tag`, with its `Taggable`
/// and its `TagQuery`, or the crate's, with its `TenantTaggable` and its `TenantTagQuery`.
trait Kit {
    type Tag: TagModel;
    type Post: Model<Key = i64> + Titled;
    /// Whether the table has the tenant column.
    const TENANTS: bool;

    async fn attach_names(
        post: i64,
        tags: &Tags<Self::Tag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<Self::Tag>>;
    async fn sync_names_with_type(
        post: i64,
        tags: &Tags<Self::Tag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<Self::Tag>>;
    async fn has_tag(post: i64, id: i64) -> laravel::Result<bool>;
    async fn detach(post: i64, ids: &[i64]) -> laravel::Result<u64>;
    async fn sync(post: i64, ids: &[i64]) -> laravel::Result<()>;
    fn tags_of(post: i64) -> Builder<Self::Tag>;
    fn with_any_tag_types(types: &[&str]) -> Builder<Self::Post>;
    fn with_all_tags(ids: &[i64]) -> Builder<Self::Post>;
    fn without_tags(ids: &[i64]) -> Builder<Self::Post>;
    async fn types() -> laravel::Result<Vec<String>>;
    async fn delete(tag: Self::Tag) -> laravel::Result<()>;
    async fn set_order(ids: &[i64]) -> laravel::Result<()>;
}

trait Titled {
    fn title(&self) -> &str;
}

impl Titled for Post {
    fn title(&self) -> &str {
        &self.title
    }
}

impl Titled for PlainPost {
    fn title(&self) -> &str {
        &self.title
    }
}

struct Spatie;

impl Kit for Spatie {
    type Tag = Tag;
    type Post = PlainPost;
    const TENANTS: bool = false;

    async fn attach_names(
        post: i64,
        tags: &Tags<Tag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<Tag>> {
        Box::pin(Taggable::new("post", post).attach_names(tags, names, tag_type)).await
    }

    async fn sync_names_with_type(
        post: i64,
        tags: &Tags<Tag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<Tag>> {
        Box::pin(Taggable::new("post", post).sync_names_with_type(tags, names, tag_type)).await
    }

    async fn has_tag(post: i64, id: i64) -> laravel::Result<bool> {
        Taggable::new("post", post).has_tag(id).await
    }

    async fn detach(post: i64, ids: &[i64]) -> laravel::Result<u64> {
        Taggable::new("post", post).detach(ids).await
    }

    async fn sync(post: i64, ids: &[i64]) -> laravel::Result<()> {
        Box::pin(Taggable::new("post", post).sync(ids)).await
    }

    fn tags_of(post: i64) -> Builder<Tag> {
        Taggable::new("post", post).tags()
    }

    fn with_any_tag_types(types: &[&str]) -> Builder<PlainPost> {
        TagQuery::with_any_tag_types(PlainPost::query(), types)
    }

    fn with_all_tags(ids: &[i64]) -> Builder<PlainPost> {
        TagQuery::with_all_tags(PlainPost::query(), ids)
    }

    fn without_tags(ids: &[i64]) -> Builder<PlainPost> {
        TagQuery::without_tags(PlainPost::query(), ids)
    }

    async fn types() -> laravel::Result<Vec<String>> {
        Tags::<Tag>::types().await
    }

    async fn delete(tag: Tag) -> laravel::Result<()> {
        tag.delete().await?;
        Ok(())
    }

    async fn set_order(ids: &[i64]) -> laravel::Result<()> {
        Box::pin(Tags::<Tag>::set_order(ids)).await
    }
}

struct TheCrate;

impl Kit for TheCrate {
    type Tag = TenantTag;
    type Post = Post;
    const TENANTS: bool = true;

    async fn attach_names(
        post: i64,
        tags: &Tags<TenantTag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<TenantTag>> {
        TenantTaggable::new("post", post)
            .attach_names(tags, names, tag_type)
            .await
    }

    async fn sync_names_with_type(
        post: i64,
        tags: &Tags<TenantTag>,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<TenantTag>> {
        TenantTaggable::new("post", post)
            .sync_names_with_type(tags, names, tag_type)
            .await
    }

    async fn has_tag(post: i64, id: i64) -> laravel::Result<bool> {
        TenantTaggable::new("post", post).has_tag(id).await
    }

    async fn detach(post: i64, ids: &[i64]) -> laravel::Result<u64> {
        TenantTaggable::new("post", post).detach(ids).await
    }

    async fn sync(post: i64, ids: &[i64]) -> laravel::Result<()> {
        TenantTaggable::new("post", post).sync(ids).await
    }

    fn tags_of(post: i64) -> Builder<TenantTag> {
        TenantTaggable::new("post", post).tags()
    }

    fn with_any_tag_types(types: &[&str]) -> Builder<Post> {
        TenantTagQuery::with_any_tag_types(Post::query(), types)
    }

    fn with_all_tags(ids: &[i64]) -> Builder<Post> {
        TenantTagQuery::with_all_tags(Post::query(), ids)
    }

    fn without_tags(ids: &[i64]) -> Builder<Post> {
        TenantTagQuery::without_tags(Post::query(), ids)
    }

    async fn types() -> laravel::Result<Vec<String>> {
        TenantTag::types().await
    }

    async fn delete(tag: TenantTag) -> laravel::Result<()> {
        tag.delete().await?;
        Ok(())
    }

    async fn set_order(ids: &[i64]) -> laravel::Result<()> {
        TenantTag::set_order(ids).await
    }
}

/// A tag as text: each part that two runs of the same work share. Its key counts from `first`,
/// the key of the run's first tag, because a sequence of PostgreSQL keeps its value after the
/// test's transaction. The times are new in each run.
fn seen<T: TagModel>(tag: &T, first: i64) -> String {
    format!(
        "{} {} {} {:?} {:?}",
        T::META.key.get(tag) - first + 1,
        T::NAME.get(tag).0,
        T::SLUG.get(tag).0,
        T::TYPE.get(tag),
        T::ORDER.get(tag),
    )
}

fn seen_all<T: TagModel>(tags: &[T], first: i64) -> String {
    let texts: Vec<_> = tags.iter().map(|tag| seen(tag, first)).collect();
    format!("{texts:?}")
}

async fn titles<M: Model + Titled>(query: Builder<M>) -> laravel::Result<String> {
    let posts = query.order_by("posts.id").get().await?;
    let titles: Vec<_> = posts.iter().map(Titled::title).collect();
    Ok(format!("{titles:?}"))
}

/// The same work through Spatie's API of `K`: what each step returns, as text.
async fn script<K: Kit>() -> laravel::Result<Vec<String>> {
    let tags = Tags::for_model::<K::Tag>("en")?;
    let key = |tag: &K::Tag| *K::Tag::META.key.get(tag);
    db::table("posts")
        .insert(db::values! { "id": 1, "title": "one" })
        .await?;
    db::table("posts")
        .insert(db::values! { "id": 2, "title": "two" })
        .await?;

    let attached = K::attach_names(1, &tags, &["Rust", "Go", "Rust"], None).await?;
    let first = key(&attached[0]);
    let colored = K::attach_names(2, &tags, &["red"], Some("color")).await?;
    let blue = K::sync_names_with_type(1, &tags, &["blue"], Some("color")).await?;
    let mut seen_by = vec![
        seen_all(&attached, first),
        seen_all(&colored, first),
        seen_all(&blue, first),
        seen_all(&K::tags_of(1).get().await?, first),
        format!("has {}", K::has_tag(1, key(&attached[1])).await?),
        format!("detached {}", K::detach(1, &[key(&attached[1])]).await?),
        format!("has {}", K::has_tag(1, key(&attached[1])).await?),
        titles(K::with_any_tag_types(&["color"])).await?,
        titles(K::with_all_tags(&[first, key(&blue[0])])).await?,
        titles(K::without_tags(&[first])).await?,
        format!("{:?}", K::types().await?),
    ];
    K::set_order(&[key(&blue[0]), key(&colored[0]), first]).await?;
    seen_by.push(seen_all(&Tags::<K::Tag>::ordered().get().await?, first));
    let mut rust = tags.find("rust", None).await?.expect("the tag Rust");
    tags.rename(&mut rust, "Rust lang").await?;
    seen_by.push(seen(&rust, first));
    let go = tags.find("Go", None).await?.expect("the tag Go");
    K::delete(go).await?;
    K::sync(2, &[]).await?;
    seen_by.push(format!(
        "assigned {}",
        db::table("taggables").count().await?
    ));
    seen_by.push(seen_all(&Tags::<K::Tag>::ordered().get().await?, first));
    Ok(seen_by)
}

/// The application's database, `app`, on the database of `deployment`, with Spatie's provider.
fn on(deployment: &Deployment) -> ApplicationBuilder {
    let url = deployment.url(60_000);
    base()
        .with_config(move |config, _| {
            config.database.add_connection(
                "app",
                laravel::config::database::ConnectionConfig::new(url.clone()),
            );
        })
        .with_providers(|providers| {
            providers.add(spatie_tags::service_provider());
        })
}

/// An application with Spatie alone: its migration and its `Tag`.
fn with_spatie_alone(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(spatie_alone())
        .with_events(|events, _| spatie_tags::listen::<PlainPost>(events))
        .create()
}

/// An application whose migration is `create_tables`.
fn with_the_crate(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(migrations())
        .with_events(|events, _| listen(events))
        .create()
}

/// An application that ran Spatie's migration, then added the tenant column.
fn with_spatie_s_migrations(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(spatie_migrations())
        .with_events(|events, _| listen(events))
        .create()
}

/// Runs the script of `K` in the application that `app` builds, with the work in `scope`, on a
/// new database of its own, `name`.
async fn run<K: Kit>(
    name: &'static str,
    app: fn(&Deployment) -> Application,
    scope: Current,
) -> Vec<String> {
    let deployment = Deployment::new(name);
    Box::pin(deployment.run(app(&deployment), async || {
        let seen = Box::pin(redhaven_tenant_contract::enter(scope, script::<K>())).await?;
        if K::TENANTS {
            let tenants: Vec<String> = db::table("tags").select(["tenant_id"]).get().await?;
            assert!(tenants.iter().all(String::is_empty), "{tenants:?}");
        }
        Ok(seen)
    }))
    .await
}

#[laravel::test]
async fn without_a_tenancy_package_the_crate_does_the_work_of_spatie_alone() {
    let alone = run::<Spatie>("parity_alone", with_spatie_alone, Current::Outside).await;
    let outside = run::<TheCrate>("parity_outside", with_the_crate, Current::Outside).await;
    let in_central = run::<TheCrate>("parity_central", with_the_crate, Current::Central).await;
    let on_spatie_s = run::<TheCrate>(
        "parity_migrated",
        with_spatie_s_migrations,
        Current::Outside,
    )
    .await;

    assert_eq!(alone.len(), 15, "{alone:#?}");
    assert!(alone[0].contains("rust"), "{alone:#?}");
    assert_eq!(alone[4..7], ["has true", "detached 1", "has false"]);
    assert_eq!(
        alone[7..10],
        [r#"["one", "two"]"#, r#"["one"]"#, r#"["two"]"#]
    );
    assert_eq!(outside, alone);
    assert_eq!(in_central, alone);
    assert_eq!(on_spatie_s, alone);
}
