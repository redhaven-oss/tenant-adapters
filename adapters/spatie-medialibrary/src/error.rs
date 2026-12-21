/// Why the crate stopped the work on the media.
///
/// Each error reaches the caller in Spatie's `spatie_medialibrary::Error::Framework`, as its source.
/// A read, a write, and a delete of a media item each return it. Only the temporary uploads' query
/// can't: there, the work finds no upload.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The program has a tenancy package, and the work is in no tenant and not in central. So the
    /// media item has no tenant.
    ///
    /// A task from `tokio::spawn` or `laravel::task::spawn` starts outside, and so does a queued job
    /// on a worker.
    #[error(
        "the work on the media is in no tenant and not in central; run it in its \
         tenant with the tenancy package: a queued job carries its tenant, and a task keeps it \
         only when the tenancy package spawns it"
    )]
    Outside,
    /// The work is in a tenant whose ID is empty, or has more than 63 characters. The message
    /// leaves the ID out.
    #[error(
        "the work on the media is in a tenant whose ID has {length} characters, \
         and a tenant's ID has 1 to 63; give each tenant an ID of 1 to 63 characters"
    )]
    InvalidTenant {
        /// The number of characters of the tenant's ID.
        length: usize,
    },
    /// The work is in a tenant whose ID can't name a directory of a disk. It is `.` or `..`, or it
    /// holds `/`, `\`, or a control character. Each tenant's files are in the directory
    /// `tenants/` and the ID, so such an ID would reach the files of another tenant.
    #[error(
        "the work on the media is in a tenant whose ID can't name a directory: it is `.` or `..`, \
         or holds `/`, `\\`, or a control character; give each tenant an ID that names a \
         directory, such as `acme`"
    )]
    UnsafeTenant,
    /// The work is in a scope of `redhaven-tenant-contract` that this version of the crate doesn't know. A
    /// later 1.x release of `redhaven-tenant-contract` can add one.
    #[error(
        "the work on the media is in a scope of `redhaven-tenant-contract` that this \
         version of `redhaven-tenant-spatie-medialibrary` doesn't know; update \
         `redhaven-tenant-spatie-medialibrary`"
    )]
    UnknownScope,
    /// The application has the provider of a Tenantry older than 0.12.1, which doesn't say through
    /// `redhaven-tenant-contract` which tenant the work is for. So the tenants would share each media
    /// item.
    ///
    /// The crate tells that Tenantry by the config section that its provider sets. The
    /// [crate docs](crate#tenantry-older-than-0121) say what it can't see.
    #[error(
        "the application has the Tenantry of `{tenantry}`, older than 0.12.1, which doesn't say \
         which tenant the work on the media is for, so the tenants would share \
         each media item; run `cargo update -p redhaven-tenantry`, or move from \
         `laravel-tenantry` to `redhaven-tenantry` 0.12.1 or later"
    )]
    OldTenantry {
        /// The crate of the older Tenantry: `redhaven-tenantry` or `laravel-tenantry`.
        tenantry: &'static str,
    },
}
