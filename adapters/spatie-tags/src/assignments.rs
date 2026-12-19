use std::collections::BTreeSet;

use laravel::db::{self, Builder};
use spatie_tags::{HasTags, Taggable, TranslatedTag};

use crate::model::{Pivot, Scope, TenantTag, TenantTags, keys, known, transaction};
use crate::tenant::Tenant;

/// The tags of a model in the work's tenant: its assignments, in Spatie's table `taggables`.
///
/// It is Spatie's `Taggable` for one tenant. Spatie's checks an ID against the tags of each tenant,
/// and its writes and deletes reach the model's assignments in each tenant. This one reads, writes,
/// and deletes only the assignments of the tenant's tags. So each assignment goes with its tag,
/// and the delete of a tenant deletes it.
///
/// Make one with [`HasTenantTags::tenant_taggable`], or with [`TenantTaggable::new`] from the
/// model's morph name and key.
///
/// The model is the application's own. With one database for each tenant, the crate can't tell
/// which tenant a model is of: keep the application's model in its tenant.
#[must_use]
#[derive(Debug, Clone, Copy)]
pub struct TenantTaggable<'a> {
    morph_type: &'a str,
    id: i64,
}

/// The tags of a model of the application in the work's tenant.
///
/// It is implemented for each model whose `HasTags::Tag` is [`TenantTag`].
pub trait HasTenantTags: HasTags<Tag = TenantTag> {
    /// The model's tags in the work's tenant. It is Spatie's `HasTags::taggable` for one tenant.
    fn tenant_taggable(&self) -> TenantTaggable<'_> {
        TenantTaggable::new(Self::META.morph, *Self::META.key.get(self))
    }
}

impl<M: HasTags<Tag = TenantTag>> HasTenantTags for M {}

impl<'a> TenantTaggable<'a> {
    /// The model of the morph name `morph_type` and the key `id`.
    pub fn new(morph_type: &'a str, id: i64) -> Self {
        Self { morph_type, id }
    }

    fn spatie(&self) -> Taggable<'a, TenantTag> {
        Taggable::for_model(self.morph_type, self.id)
    }

    fn assignments(&self, tenant: &Tenant) -> db::Builder {
        Pivot::of_the_application()
            .of(self.morph_type, self.id)
            .filter(db::col("tag_id").is_in(keys(tenant)))
    }

    /// A query of the model's tags in the work's tenant, in the order of the tenant's tags.
    ///
    /// It is Spatie's `Taggable::tags`, which reads through `TagModel::query`.
    pub fn tags(&self) -> Builder<TenantTag> {
        self.spatie().tags()
    }

    /// A query of the model's tags of the type `tag_type`. `None` is the tags of no type.
    pub fn tags_with_type(&self, tag_type: Option<&str>) -> Builder<TenantTag> {
        self.spatie().tags_with_type(tag_type)
    }

    /// The model's tags, each with its name and its slug in the locale of `tags`.
    ///
    /// # Errors
    ///
    /// The database's error.
    pub async fn translated(
        &self,
        tags: &TenantTags,
    ) -> laravel::Result<Vec<TranslatedTag<TenantTag>>> {
        self.spatie().translated(tags).await
    }

    /// Whether the model has a tag of the type `tag_type` whose name or slug is `name`.
    ///
    /// # Errors
    ///
    /// The database's error.
    pub async fn has_name(
        &self,
        tags: &TenantTags,
        name: &str,
        tag_type: Option<&str>,
    ) -> laravel::Result<bool> {
        self.spatie().has_name(tags, name, tag_type).await
    }

    /// Whether the model has the tag `id` of the work's tenant.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error) where the work has no tenant, and the database's error.
    pub async fn has_tag(&self, id: i64) -> laravel::Result<bool> {
        let tenant = Tenant::of_the_work()?;
        self.assignments(&tenant)
            .filter(db::col("tag_id").eq(id))
            .exists()
            .await
    }

    /// Gives the model the tags `ids` of the work's tenant, beside its others.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error) where the work has no tenant. Spatie's
    /// `Error::UnknownTag` where an ID is no tag of the tenant. The database's error. Each error
    /// writes nothing.
    pub async fn attach(&self, ids: &[i64]) -> laravel::Result<()> {
        let tenant = Tenant::of_the_work()?;
        transaction(async |_| {
            known(&tenant, ids, Scope::All).await?;
            self.spatie().attach(ids).await
        })
        .await
    }

    /// Gives the model the tags `ids` of the work's tenant, in the place of its tags of the tenant.
    /// An empty `ids` deletes each.
    ///
    /// # Errors
    ///
    /// As [`attach`](Self::attach). Each error writes nothing.
    pub async fn sync(&self, ids: &[i64]) -> laravel::Result<()> {
        self.replace(ids, Scope::All).await
    }

    /// Gives the model the tags `ids` of the type `tag_type`, in the place of its tags of the
    /// tenant of that type. Its tags of the other types stay.
    ///
    /// # Errors
    ///
    /// As [`attach`](Self::attach), and Spatie's `Error::TypeMismatch` where a tag of `ids` has
    /// another type. Each error writes nothing.
    pub async fn sync_with_type(&self, ids: &[i64], tag_type: Option<&str>) -> laravel::Result<()> {
        self.replace(ids, Scope::Type(tag_type)).await
    }

    async fn replace(&self, ids: &[i64], scope: Scope<'_>) -> laravel::Result<()> {
        let tenant = Tenant::of_the_work()?;
        transaction(async |_| {
            known(&tenant, ids, scope).await?;
            let mut obsolete = self
                .assignments(&tenant)
                .filter(db::col("tag_id").is_not_in(ids));
            if let Scope::Type(tag_type) = scope {
                let of_the_type =
                    keys(&tenant).filter(db::col(TenantTag::r#type.name()).eq(tag_type));
                obsolete = obsolete.filter(db::col("tag_id").is_in(of_the_type));
            }
            obsolete.delete().await?;
            self.spatie().attach(ids).await
        })
        .await
    }

    /// Finds or creates the tags `names` of the type `tag_type` in the work's tenant, and gives
    /// them to the model beside its others.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error) where the work has no tenant, Spatie's errors of a
    /// name, and the database's error. Each error writes nothing.
    pub async fn attach_names(
        &self,
        tags: &TenantTags,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<TenantTag>> {
        self.names(tags, names, tag_type, Names::Attach).await
    }

    /// Finds or creates the tags `names` of the type `tag_type`, and gives them to the model in
    /// the place of each of its tags of the tenant.
    ///
    /// # Errors
    ///
    /// As [`attach_names`](Self::attach_names).
    pub async fn sync_names(
        &self,
        tags: &TenantTags,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<TenantTag>> {
        self.names(tags, names, tag_type, Names::Sync).await
    }

    /// Finds or creates the tags `names` of the type `tag_type`, and gives them to the model in
    /// the place of its tags of the tenant of that type.
    ///
    /// # Errors
    ///
    /// As [`attach_names`](Self::attach_names).
    pub async fn sync_names_with_type(
        &self,
        tags: &TenantTags,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<Vec<TenantTag>> {
        self.names(tags, names, tag_type, Names::SyncType).await
    }

    async fn names(
        &self,
        tags: &TenantTags,
        names: &[&str],
        tag_type: Option<&str>,
        write: Names,
    ) -> laravel::Result<Vec<TenantTag>> {
        Tenant::of_the_work()?;
        transaction(async |_| {
            let mut found = tags.find_many_or_create(names, tag_type).await?;
            let mut seen = BTreeSet::new();
            found.retain(|tag| seen.insert(tag.id));
            let ids: Vec<i64> = found.iter().map(|tag| tag.id).collect();
            match write {
                Names::Attach => self.attach(&ids).await?,
                Names::Sync => self.sync(&ids).await?,
                Names::SyncType => self.sync_with_type(&ids, tag_type).await?,
            }
            Ok(found)
        })
        .await
    }

    /// Takes the tags `ids` of the work's tenant from the model. The tags stay. It returns the
    /// number of assignments it deleted.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error) where the work has no tenant, and the database's error.
    pub async fn detach(&self, ids: &[i64]) -> laravel::Result<u64> {
        let tenant = Tenant::of_the_work()?;
        self.assignments(&tenant)
            .filter(db::col("tag_id").is_in(ids))
            .delete()
            .await
    }

    /// Takes the tags of the type `tag_type` whose name or slug is in `names` from the model. It
    /// creates no tag, and the tags stay.
    ///
    /// # Errors
    ///
    /// As [`detach`](Self::detach).
    pub async fn detach_names(
        &self,
        tags: &TenantTags,
        names: &[&str],
        tag_type: Option<&str>,
    ) -> laravel::Result<u64> {
        let tenant = Tenant::of_the_work()?;
        let matching = tags
            .matching_many(names, tag_type)
            .select_column(TenantTag::id.name());
        self.assignments(&tenant)
            .filter(db::col("tag_id").is_in(matching))
            .delete()
            .await
    }

    /// Takes each tag of the work's tenant from the model. The model's tags of the other tenants
    /// stay, and so do the tags.
    ///
    /// # Errors
    ///
    /// As [`detach`](Self::detach).
    pub async fn detach_all(&self) -> laravel::Result<u64> {
        let tenant = Tenant::of_the_work()?;
        self.assignments(&tenant).delete().await
    }
}

#[derive(Clone, Copy)]
enum Names {
    Attach,
    Sync,
    SyncType,
}
