use spatie_medialibrary::{DefaultPathGenerator, MediaLibrary};

use crate::paths::TenantPathGenerator;
use crate::repository::TenantRepository;

/// Gives `library` the tenants: [`TenantRepository`] for its rows, and [`TenantPathGenerator`]
/// for its files.
///
/// ```no_run
/// # fn example() {
/// let mut library = spatie_medialibrary::MediaLibrary::from_config(&laravel::config());
/// redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);
/// # }
/// ```
///
/// Register the library with `services.instance(library)`, so that requests, workers, and
/// commands each resolve it. A library of `MediaLibrary::new()` elsewhere has Spatie's repository,
/// which reads every tenant's rows. An application with a path generator of its own gives it to
/// [`TenantPathGenerator`] after this call.
pub fn tenant_library(library: &mut MediaLibrary) -> &mut MediaLibrary {
    library
        .repository(TenantRepository)
        .path_generator(TenantPathGenerator(DefaultPathGenerator::default()))
}
