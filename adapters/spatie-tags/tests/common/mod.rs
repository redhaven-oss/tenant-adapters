#![allow(
    dead_code,
    unused_imports,
    reason = "each test file uses a part of this module"
)]

use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::event::Dispatcher;
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use redhaven_tenant_contract::{Current, Id};
use redhaven_tenant_spatie_tags::{TenantTag, TenantTaggable, TenantTags};
use spatie_tags::{HasTags, Tag, TagModel, Tags};

pub mod deployment;

laravel::db::migrations!(pub fn migrations = "tests/migrations");

/// A post of the application, whose tags are the crate's.
#[model(morph = "post")]
pub struct Post {
    pub id: i64,
    pub title: String,
}

impl HasTags for Post {
    type Tag = TenantTag;
}

/// The same post, whose tags are Spatie's own `Tag`: the application of Spatie alone.
#[model(table = "posts", morph = "post")]
pub struct PlainPost {
    pub id: i64,
    pub title: String,
}

impl HasTags for PlainPost {
    type Tag = Tag;
}

/// An application with one database, which has the crate's tables and the posts.
pub fn create() -> Application {
    configure().refresh_database().create()
}

/// An application whose migration is `create_tables`, with Spatie's provider and its listener of
/// the posts' deletes.
pub fn configure() -> ApplicationBuilder {
    base()
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(spatie_tags::service_provider());
        })
        .with_events(|events, _| listen(events))
}

/// Spatie's listener, which takes each tag from a deleted post.
pub fn listen(events: &mut Dispatcher) {
    spatie_tags::listen::<Post>(events);
}

/// An application with one database, and nothing of Spatie's.
pub fn base() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_config(move |config, _| {
            config.database.default = "app".into();
            config.database.add_connection("app", database());
        })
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

/// Spatie's `Tags` of the crate's model, in English.
pub fn tags() -> TenantTags {
    Tags::for_model::<TenantTag>("en").expect("`en` is a locale")
}

/// The English name of `tag`.
pub fn name<T: TagModel>(tag: &T) -> String {
    T::NAME.get(tag).0["en"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// The English names of `tags`, in their order.
pub fn names<T: TagModel>(tags: &[T]) -> Vec<String> {
    tags.iter().map(name).collect()
}

/// Finds or creates the tag `name` of no type, in the tenant of the work.
pub async fn tag(name: &str) -> laravel::Result<TenantTag> {
    tags().find_or_create(name, None).await
}

/// Creates the post `title`.
pub async fn post(title: &str) -> laravel::Result<Post> {
    create!(Post { title }).await
}

/// The crate's tags of the post `id`.
pub fn post_s(id: i64) -> TenantTaggable<'static> {
    TenantTaggable::new("post", id)
}

/// The tenant and the English name of each row of `tags`, in the order of the tenants, then of the
/// names. `""` is no tenant.
pub async fn rows() -> laravel::Result<Vec<(String, String)>> {
    let mut rows: Vec<(String, String)> = TenantTag::query()
        .get()
        .await?
        .iter()
        .map(|tag| (tag.tenant_id.clone(), name(tag)))
        .collect();
    rows.sort_unstable();
    Ok(rows)
}

/// A row of `rows`.
pub fn row(tenant: &str, name: &str) -> (String, String) {
    (tenant.to_owned(), name.to_owned())
}

/// Each assignment of `taggables`: the tenant and the name of its tag, and the key of its post, in
/// that order.
pub async fn assignments() -> laravel::Result<Vec<(String, String, i64)>> {
    let pairs: Vec<(i64, i64)> = db::table("taggables")
        .select(["tag_id", "taggable_id"])
        .get()
        .await?;
    let tags = TenantTag::query().get().await?;
    let mut found = Vec::new();
    for (tag_id, post) in pairs {
        let tag = tags
            .iter()
            .find(|tag| tag.id == tag_id)
            .expect("a key to a tag");
        found.push((tag.tenant_id.clone(), name(tag), post));
    }
    found.sort_unstable();
    Ok(found)
}

/// An assignment of `assignments`.
pub fn assignment(tenant: &str, name: &str, post: i64) -> (String, String, i64) {
    (tenant.to_owned(), name.to_owned(), post)
}

/// How many rows `table` holds.
pub async fn count(table: &str) -> laravel::Result<u64> {
    db::table(table).count().await
}

/// The crate's error.
pub type AdapterError = redhaven_tenant_spatie_tags::Error;

/// The error of the crate in `error`.
pub fn adapter(error: &laravel::Error) -> &AdapterError {
    error
        .downcast_ref::<AdapterError>()
        .unwrap_or_else(|| panic!("an error of the adapter, not: {error}"))
}

/// Whether the crate's error in `error` is `Error::Outside`.
pub fn is_outside(error: &laravel::Error) -> bool {
    matches!(adapter(error), AdapterError::Outside)
}

/// Spatie's error in `error`.
pub fn spatie(error: &laravel::Error) -> &spatie_tags::Error {
    error
        .downcast_ref::<spatie_tags::Error>()
        .unwrap_or_else(|| panic!("an error of Spatie's, not: {error}"))
}
