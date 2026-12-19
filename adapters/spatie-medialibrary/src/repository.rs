use std::collections::BTreeMap;
use std::pin::Pin;

use laravel::db::{Builder, Values};
use laravel::model::create;
use spatie_medialibrary::{Error as MediaError, Media, ModelRef, Repository, Result};

use crate::models::TenantMedia;
use crate::tenant::Tenant;

type Boxed<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

const PAGE: u64 = 128;

/// Spatie's persistence of media, in [`TenantMedia`]: each statement holds the rows of the work's
/// tenant alone.
///
/// Each read, write, and delete finds the tenant first. Where it can't, it returns the crate's
/// [`Error`](crate::Error) as the source of Spatie's `Error::Framework`, and runs no statement.
/// A media item's key names a row of the work's tenant: with a database for each tenant, two
/// tenants each have a media item `1`.
#[derive(Clone, Copy, Debug, Default)]
pub struct TenantRepository;

impl Repository for TenantRepository {
    fn find(&self, id: i64) -> Boxed<'_, Option<Media>> {
        Box::pin(find(id))
    }

    fn get<'a>(&'a self, owner: &'a ModelRef, collection: &'a str) -> Boxed<'a, Vec<Media>> {
        Box::pin(get(owner, collection))
    }

    fn get_many<'a>(
        &'a self,
        owners: &'a [ModelRef],
        collection: &'a str,
    ) -> Boxed<'a, Vec<Media>> {
        Box::pin(get_many(owners, collection))
    }

    fn page(&self, after: i64) -> Boxed<'_, Vec<Media>> {
        Box::pin(page(after))
    }

    fn insert<'a>(&'a self, media: &'a Media) -> Boxed<'a, i64> {
        Box::pin(insert(media))
    }

    fn update<'a>(&'a self, media: &'a Media, revision: i64) -> Boxed<'a, u64> {
        Box::pin(update(media, revision))
    }

    fn delete(&self, id: i64) -> Boxed<'_, ()> {
        Box::pin(delete(id))
    }
}

fn tenant() -> Result<Tenant> {
    Tenant::of_the_work().map_err(|error| MediaError::Framework(Box::new(error)))
}

fn of_the_tenant(tenant: &Tenant) -> Builder<TenantMedia> {
    TenantMedia::query().filter(TenantMedia::tenant_id.eq(tenant.as_str()))
}

fn stored_key(owner: &ModelRef) -> Result<String> {
    Ok(serde_json::to_string(&owner.id)?)
}

fn in_the_collection(query: Builder<TenantMedia>, collection: &str) -> Builder<TenantMedia> {
    if collection == "*" {
        query
    } else {
        query.filter(TenantMedia::collection_name.eq(collection))
    }
}

fn data(rows: Vec<TenantMedia>) -> Vec<Media> {
    rows.into_iter().map(|row| row.data).collect()
}

async fn find(id: i64) -> Result<Option<Media>> {
    let tenant = tenant()?;
    let row = of_the_tenant(&tenant).find(id).await?;
    Ok(row.map(|row| row.data))
}

async fn get(owner: &ModelRef, collection: &str) -> Result<Vec<Media>> {
    let tenant = tenant()?;
    let query = of_the_tenant(&tenant)
        .filter(TenantMedia::owner_kind.eq(&owner.kind))
        .filter(TenantMedia::owner_id.eq(stored_key(owner)?));
    let rows = in_the_collection(query, collection).get().await?;
    Ok(data(rows))
}

async fn get_many(owners: &[ModelRef], collection: &str) -> Result<Vec<Media>> {
    let tenant = tenant()?;
    let mut keys: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for owner in owners {
        keys.entry(&owner.kind)
            .or_default()
            .push(stored_key(owner)?);
    }
    let mut media = Vec::new();
    for (kind, keys) in keys {
        let query = of_the_tenant(&tenant)
            .filter(TenantMedia::owner_kind.eq(kind))
            .filter(TenantMedia::owner_id.is_in(keys));
        let rows = in_the_collection(query, collection).get().await?;
        media.extend(data(rows));
    }
    Ok(media)
}

async fn page(after: i64) -> Result<Vec<Media>> {
    let tenant = tenant()?;
    let rows = of_the_tenant(&tenant)
        .filter(TenantMedia::id.gt(after))
        .order_by(TenantMedia::id.asc())
        .limit(PAGE)
        .get()
        .await?;
    Ok(data(rows))
}

async fn insert(media: &Media) -> Result<i64> {
    let tenant = tenant()?;
    let row = create!(TenantMedia {
        tenant_id: tenant.as_str(),
        owner_kind: media.owner.kind.as_str(),
        owner_id: stored_key(&media.owner)?,
        collection_name: media.collection_name.as_str(),
        revision: media.revision,
        data: media.clone(),
    })
    .await?;
    Ok(row.id)
}

async fn update(media: &Media, revision: i64) -> Result<u64> {
    let tenant = tenant()?;
    let values = Values::new()
        .set(TenantMedia::revision.name(), media.revision)
        .set(TenantMedia::data.name(), media.clone());
    let rows = of_the_tenant(&tenant)
        .filter(TenantMedia::id.eq(media.id))
        .filter(TenantMedia::revision.eq(revision))
        .update_values(values)
        .await?;
    Ok(rows)
}

async fn delete(id: i64) -> Result<()> {
    let tenant = tenant()?;
    of_the_tenant(&tenant)
        .filter(TenantMedia::id.eq(id))
        .delete()
        .await?;
    Ok(())
}
