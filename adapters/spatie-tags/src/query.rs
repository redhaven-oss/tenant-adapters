use std::collections::BTreeSet;

use laravel::db::{self, Builder};
use spatie_tags::{HasTags, TagModel, TagQuery};

use crate::model::{Pivot, TenantTag, TenantTags, key_of};

/// The filters of a query of the application's models by their tags in the work's tenant.
///
/// It is Spatie's `TagQuery` for one tenant, with the same methods. Spatie's filters by IDs and by
/// types read the assignments of each tenant's tags. These read only the tenant's. Its filters by
/// names are Spatie's, which read the tenant's tags through `TagModel::query`.
///
/// Where the work has no tenant, each filter by IDs and by types matches no tag. Import this trait
/// in the place of Spatie's: the two have the same method names.
pub trait TenantTagQuery: Sized {
    /// The models with at least one of the tags `ids`. An empty `ids` matches none.
    #[must_use]
    fn with_any_tags(self, ids: &[i64]) -> Self;
    /// The models with each of the tags `ids`. An empty `ids` leaves the query as it is.
    #[must_use]
    fn with_all_tags(self, ids: &[i64]) -> Self;
    /// The models with none of the tags `ids`.
    #[must_use]
    fn without_tags(self, ids: &[i64]) -> Self;
    /// The models with at least one tag of one of the types `types`.
    #[must_use]
    fn with_any_tag_types(self, types: &[&str]) -> Self;
    /// The models with at least one tag of the type `tag_type` whose name or slug is in `names`.
    #[must_use]
    fn with_any_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self;
    /// The models with a tag of the type `tag_type` for each of `names`.
    #[must_use]
    fn with_all_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self;
    /// The models with no tag of the type `tag_type` whose name or slug is in `names`.
    #[must_use]
    fn without_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self;
    /// The models with at least one tag of any type whose name or slug is in `names`.
    #[must_use]
    fn with_any_tag_names_of_any_type(self, tags: &TenantTags, names: &[&str]) -> Self;
    /// The models with each tag of any type whose name or slug is in `names`.
    #[must_use]
    fn with_all_tag_names_of_any_type(self, tags: &TenantTags, names: &[&str]) -> Self;
}

impl<M: HasTags<Tag = TenantTag>> TenantTagQuery for Builder<M> {
    fn with_any_tags(self, ids: &[i64]) -> Self {
        self.filter(key_of::<M>().is_in(assigned::<M>(db::col("tag_id").is_in(ids))))
    }

    fn with_all_tags(mut self, ids: &[i64]) -> Self {
        for id in ids.iter().collect::<BTreeSet<_>>() {
            self = TenantTagQuery::with_any_tags(self, &[*id]);
        }
        self
    }

    fn without_tags(self, ids: &[i64]) -> Self {
        self.filter(key_of::<M>().is_not_in(assigned::<M>(db::col("tag_id").is_in(ids))))
    }

    fn with_any_tag_types(self, types: &[&str]) -> Self {
        let of_the_types = <TenantTag as TagModel>::query()
            .filter(db::col(TenantTag::r#type.name()).is_in(types))
            .select_column(TenantTag::id.name());
        self.filter(key_of::<M>().is_in(assigned::<M>(db::col("tag_id").is_in(of_the_types))))
    }

    fn with_any_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self {
        TagQuery::with_any_tag_names(self, tags, names, tag_type)
    }

    fn with_all_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self {
        TagQuery::with_all_tag_names(self, tags, names, tag_type)
    }

    fn without_tag_names(self, tags: &TenantTags, names: &[&str], tag_type: Option<&str>) -> Self {
        TagQuery::without_tag_names(self, tags, names, tag_type)
    }

    fn with_any_tag_names_of_any_type(self, tags: &TenantTags, names: &[&str]) -> Self {
        TagQuery::with_any_tag_names_of_any_type(self, tags, names)
    }

    fn with_all_tag_names_of_any_type(self, tags: &TenantTags, names: &[&str]) -> Self {
        TagQuery::with_all_tag_names_of_any_type(self, tags, names)
    }
}

fn assigned<M: HasTags>(tag: db::Condition) -> db::Builder {
    let pivot = Pivot::of_the_application();
    let of_the_tenant = <TenantTag as TagModel>::query().select_column(TenantTag::id.name());
    db::table(pivot.table.as_str())
        .select([pivot.owner_id.as_str()])
        .filter(db::col(pivot.owner_type.as_str()).eq(M::META.morph))
        .filter(db::col("tag_id").is_in(of_the_tenant))
        .filter(tag)
}
