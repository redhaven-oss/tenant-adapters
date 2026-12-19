use laravel::db::Builder;
use laravel::model::{Column, Draft, Hooks, model};
use spatie_medialibrary::uploads::TemporaryUploadModel;
use spatie_medialibrary::{Error as MediaError, Media};

use crate::tenant::Tenant;

/// A media item of one tenant, in the table `media`.
///
/// It is Spatie's `MediaRecord`, with the column `tenant_id`. [`TenantRepository`] reads and
/// writes it, and holds each statement to the rows of the work's tenant.
///
/// [`TenantRepository`]: crate::TenantRepository
#[model(table = "media")]
pub struct TenantMedia {
    /// The key.
    pub id: i64,
    /// The ID of the media item's tenant. It is empty for a media item of no tenant.
    pub tenant_id: String,
    /// The morph alias of the media item's owner.
    pub owner_kind: String,
    /// The owner's key, as JSON.
    pub owner_id: String,
    /// The collection that holds the media item.
    pub collection_name: String,
    /// The revision that each write of the media item increments.
    pub revision: i64,
    /// Spatie's media item.
    pub data: Media,
}

/// A temporary upload of one tenant, in the table `temporary_uploads`.
///
/// It is Spatie's `TemporaryUpload`, with the column `tenant_id`. Spatie reads it through
/// `TemporaryUploadModel::upload_query`, which holds the uploads of the work's tenant alone. Each
/// create writes the tenant's ID.
#[model(table = "temporary_uploads", hooks)]
pub struct TenantTemporaryUpload {
    /// The key.
    pub id: i64,
    /// The ID of the upload's tenant. It is empty for an upload of no tenant.
    pub tenant_id: String,
    /// The session that uploaded the file.
    pub session_id: String,
    /// The UUID of the upload's media item.
    pub uuid: Option<String>,
    /// The key of the upload's media item.
    pub media_id: Option<i64>,
    /// When the file was uploaded, in seconds.
    pub uploaded_at: i64,
}

impl Hooks for TenantTemporaryUpload {
    fn creating(draft: &mut Draft<Self>) -> impl Future<Output = laravel::Result<()>> + Send {
        let written = Tenant::of_the_work()
            .map(|tenant| draft.set(Self::tenant_id, tenant.as_str().to_owned()));
        std::future::ready(written.map_err(|error| MediaError::Framework(Box::new(error)).into()))
    }
}

impl TemporaryUploadModel for TenantTemporaryUpload {
    const SESSION: Column<Self, String> = Self::session_id;
    const UUID: Column<Self, Option<String>> = Self::uuid;
    const MEDIA_ID: Column<Self, Option<i64>> = Self::media_id;
    const CREATED_AT: Column<Self, i64> = Self::uploaded_at;

    fn upload_query() -> Builder<Self> {
        let query = Self::query();
        match Tenant::of_the_work() {
            Ok(tenant) => query.filter(Self::tenant_id.eq(tenant.as_str())),
            Err(_) => query.filter(Self::id.is_in(Vec::<i64>::new())),
        }
    }
}
