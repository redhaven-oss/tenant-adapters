use spatie_medialibrary::{DefaultPathGenerator, Media, PathGenerator};

use crate::tenant::Tenant;

/// Spatie's paths of a media item's files, in the directory of the work's tenant.
///
/// It puts the path of the generator `P` in `tenants/` and the tenant's ID, as in
/// `tenants/acme/7/…/photo.png`, on each disk. In central, and without a tenancy package, the
/// path is the path of `P`. Tenantry's `tenants::delete` deletes the directory `tenants/` and the
/// tenant's ID from each disk, so the files of a deleted tenant go with it.
///
/// The work's tenant names the directory. Spatie calls the generator after the repository finds or
/// writes the media item, which fails where the work has no tenant.
#[derive(Clone, Debug, Default)]
pub struct TenantPathGenerator<P = DefaultPathGenerator>(pub P);

impl<P: PathGenerator> PathGenerator for TenantPathGenerator<P> {
    fn directory(&self, media: &Media) -> String {
        in_the_tenant(self.0.directory(media))
    }

    fn conversions_directory(&self, media: &Media) -> String {
        in_the_tenant(self.0.conversions_directory(media))
    }

    fn responsive_directory(&self, media: &Media) -> String {
        in_the_tenant(self.0.responsive_directory(media))
    }
}

fn in_the_tenant(path: String) -> String {
    let directory = Tenant::of_the_work()
        .ok()
        .and_then(|tenant| tenant.directory());
    match directory {
        Some(directory) => format!("{directory}/{path}"),
        None => path,
    }
}
