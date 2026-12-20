use std::collections::BTreeSet;
use std::pin::Pin;

use laravel::db::{self, Builder, Json};
use laravel::model::{Changes, Column, Draft, Hooks, Model, model};
use laravel::time::Timestamp;
use serde_json::Value;
use spatie_tags::spatie_translatable::{self, HasTranslations};
use spatie_tags::{Config, Error as TagsError, TagModel, Tags};

use crate::error::Error;
use crate::tenant::{COLUMN, TAGS, Tenant};

/// Spatie's `Tags` of [`TenantTag`]: its lookups, its creates, and its renames, in one locale.
///
/// Make one with `spatie_tags::Tags::for_model::<TenantTag>("en")`.
pub type TenantTags = Tags<TenantTag>;

/// A tag of one tenant, in the table `tags`.
///
/// It is Spatie's `Tag`, with the column `tenant_id`, and Spatie's `TagModel`. Spatie reads it
/// through `TagModel::query`, which holds the tags of the work's tenant alone.
///
/// Each create writes the work's tenant, and the next place in the order of the tenant's tags.
/// Each update and each delete of a model refuses a tag of another tenant with
/// [`Error::OtherTenant`]. With a database for each tenant, another tenant has a row of the same
/// key.
///
/// The model's own `TenantTag::query()` is the framework's: it reads the tags of each tenant. Read
/// through [`TenantTags`], or `<TenantTag as TagModel>::query()`.
#[model(table = "tags", hooks)]
pub struct TenantTag {
    /// The key.
    pub id: i64,
    /// The ID of the tag's tenant. It is empty for a tag of no tenant.
    pub tenant_id: String,
    /// The names, by locale, such as `{"en":"Rust","nl":"Rust"}`.
    pub name: Json<Value>,
    /// The slugs, by locale, which Spatie makes from the names.
    pub slug: Json<Value>,
    /// The namespace. `None` is a namespace of its own: the tags of no type.
    pub r#type: Option<String>,
    /// The tag's place in the order of its tenant's tags.
    pub order_column: Option<i32>,
    /// When the tag was created.
    pub created_at: Option<Timestamp>,
    /// When the tag last changed.
    pub updated_at: Option<Timestamp>,
}

impl Hooks for TenantTag {
    async fn creating(draft: &mut Draft<Self>) -> laravel::Result<()> {
        let tenant = Tenant::of_the_work()?;
        if draft.get(Self::order_column).is_none_or(Option::is_none) {
            let last = rows(&tenant)
                .max::<i32>(Self::order_column.name())
                .await?
                .unwrap_or(0);
            let next = last.checked_add(1).ok_or(TagsError::InvalidOrder)?;
            draft.set(Self::order_column, Some(next));
        }
        draft.set(Self::tenant_id, tenant.as_str().to_owned());
        spatie_tags::model::creating(draft).await
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.has(Self::tenant_id) {
            return Err(Error::OtherTenant.into());
        }
        of_the_work(&self.tenant_id)?;
        spatie_tags::model::updating(self, changes).await
    }

    fn deleting(&self) -> impl Future<Output = laravel::Result<()>> + Send {
        std::future::ready(of_the_work(&self.tenant_id))
    }
}

fn of_the_work(tenant_id: &str) -> laravel::Result<()> {
    if Tenant::of_the_work()?.as_str() == tenant_id {
        Ok(())
    } else {
        Err(Error::OtherTenant.into())
    }
}

impl TagModel for TenantTag {
    const NAME: Column<Self, Json<Value>> = Self::name;
    const SLUG: Column<Self, Json<Value>> = Self::slug;
    const TYPE: Column<Self, Option<String>> = Self::r#type;
    const ORDER: Column<Self, Option<i32>> = Self::order_column;

    fn query() -> Builder<Self> {
        match Tenant::of_the_work() {
            Ok(tenant) => Self::query().filter(Self::tenant_id.eq(tenant.as_str())),
            Err(_) => Self::query().filter(Self::id.is_in(Vec::<i64>::new())),
        }
    }
}

impl HasTranslations for TenantTag {
    const TRANSLATABLE: &'static [&'static str] = &["name", "slug"];

    fn translation_attribute(&self, column: &str) -> Option<&Value> {
        match column {
            "name" => Some(&self.name.0),
            "slug" => Some(&self.slug.0),
            _ => None,
        }
    }

    fn translation_attribute_mut(
        &mut self,
        column: &str,
    ) -> spatie_translatable::Result<&mut Value> {
        match column {
            "name" => Ok(&mut self.name.0),
            "slug" => Ok(&mut self.slug.0),
            _ => Err(spatie_translatable::Error::UnknownColumn(column.into())),
        }
    }
}

impl TenantTag {
    /// The types of the work's tenant's tags, in the order of their names, each once.
    ///
    /// It is Spatie's `Tags::types` for one tenant. Spatie's reads the table with no scope, so in
    /// one database it lists the types of each tenant.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`] where the work has no tenant, and the database's error.
    pub async fn types() -> laravel::Result<Vec<String>> {
        let tenant = Tenant::of_the_work()?;
        rows(&tenant)
            .filter(db::col(Self::r#type.name()).is_not_null())
            .distinct()
            .order_by(Self::r#type.name())
            .pluck(Self::r#type.name())
            .await
    }

    /// Gives the tags `ids` of the work's tenant the places 1, 2, 3, and on, in their order. The
    /// tenant's other tags keep their places.
    ///
    /// It is Spatie's `Tags::set_order` for one tenant. Spatie's writes a tag of any tenant by its
    /// key.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`] where the work has no tenant. Spatie's `Error::InvalidOrder` where an
    /// ID is twice in `ids`, or `ids` has more than `i32::MAX`. Spatie's `Error::UnknownTag` where
    /// an ID is no tag of the tenant. The database's error. Each error leaves the order as it was.
    pub async fn set_order(ids: &[i64]) -> laravel::Result<()> {
        let tenant = Tenant::of_the_work()?;
        if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            return Err(TagsError::InvalidOrder.into());
        }
        let last = i32::try_from(ids.len()).map_err(|_| TagsError::InvalidOrder)?;
        transaction(async |_| {
            known(&tenant, ids, Scope::All).await?;
            for (place, id) in (1..=last).zip(ids) {
                rows(&tenant)
                    .filter(db::col(Self::id.name()).eq(*id))
                    .update(db::Values::new().set(Self::order_column.name(), place))
                    .await?;
            }
            Ok(())
        })
        .await
    }
}

pub(crate) fn transaction<T, F>(work: F) -> Pin<Box<impl Future<Output = laravel::Result<T>>>>
where
    F: AsyncFnOnce(&mut db::Transaction<'_>) -> laravel::Result<T>,
{
    Box::pin(db::transaction(work))
}

pub(crate) fn rows(tenant: &Tenant) -> db::Builder {
    db::table(TAGS).filter(db::col(COLUMN).eq(tenant.as_str()))
}

pub(crate) fn keys(tenant: &Tenant) -> db::Builder {
    rows(tenant).select([TenantTag::id.name()])
}

#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    All,
    Type(Option<&'a str>),
}

pub(crate) async fn known(tenant: &Tenant, ids: &[i64], scope: Scope<'_>) -> laravel::Result<()> {
    let count = ids.iter().collect::<BTreeSet<_>>().len() as u64;
    let query = rows(tenant).filter(db::col(TenantTag::id.name()).is_in(ids));
    if query.count().await? != count {
        return Err(TagsError::UnknownTag.into());
    }
    if let Scope::Type(tag_type) = scope
        && query
            .filter(db::col(TenantTag::r#type.name()).eq(tag_type))
            .count()
            .await?
            != count
    {
        return Err(TagsError::TypeMismatch.into());
    }
    Ok(())
}

pub(crate) struct Pivot {
    pub(crate) table: String,
    pub(crate) owner_type: String,
    pub(crate) owner_id: String,
}

impl Pivot {
    pub(crate) fn of_the_application() -> Self {
        let config = laravel::config()
            .get::<Config>()
            .cloned()
            .unwrap_or_default();
        Self {
            owner_type: format!("{}_type", config.morph_name),
            owner_id: format!("{}_id", config.morph_name),
            table: config.table,
        }
    }

    pub(crate) fn of(&self, owner_type: &str, owner_id: i64) -> db::Builder {
        db::table(self.table.as_str())
            .filter(db::col(self.owner_type.as_str()).eq(owner_type))
            .filter(db::col(self.owner_id.as_str()).eq(owner_id))
    }
}

pub(crate) fn key_of<M: Model>() -> db::Expr {
    db::col(format!("{}.{}", M::META.table, M::META.key.name()))
}
