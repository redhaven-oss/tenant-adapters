/// Why the crate stopped the work on the tags.
///
/// Each error reaches the caller in a [`laravel::Error`], so `?` returns it from a handler. A read
/// through Spatie's `TagModel::query` finds no tag in the same place, because that query can't
/// return an error. `downcast_ref::<redhaven_tenant_spatie_tags::Error>()` reads it back.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The program has a tenancy package, and the work is in no tenant and not in central. So the
    /// tag has no tenant.
    ///
    /// A task from `tokio::spawn` or `laravel::task::spawn` starts outside, and so does a queued job
    /// on a worker.
    #[error(
        "the work on the tags is in no tenant and not in central; run it in its tenant with the \
         tenancy package: a queued job carries its tenant, and a task keeps it only when the \
         tenancy package spawns it"
    )]
    Outside,
    /// The work is in a tenant whose ID is empty, or has more than 63 characters. The message
    /// leaves the ID out.
    #[error(
        "the work on the tags is in a tenant whose ID has {length} characters, and a tenant's ID \
         has 1 to 63; give each tenant an ID of 1 to 63 characters"
    )]
    InvalidTenant {
        /// The number of characters of the tenant's ID.
        length: usize,
    },
    /// The work is in a scope of `redhaven-tenant-contract` that this version of the crate doesn't know. A
    /// later 1.x release of `redhaven-tenant-contract` can add one.
    #[error(
        "the work on the tags is in a scope of `redhaven-tenant-contract` that this version of \
         `redhaven-tenant-spatie-tags` doesn't know; update `redhaven-tenant-spatie-tags`"
    )]
    UnknownScope,
    /// The application has the provider of a Tenantry older than 0.12.1, which doesn't say through
    /// `redhaven-tenant-contract` which tenant the work is for. So the tenants would share each tag.
    ///
    /// The crate tells that Tenantry by the config section that its provider sets. The
    /// [crate docs](crate#tenantry-older-than-0121) say what it can't see.
    #[error(
        "the application has the Tenantry of `{tenantry}`, older than 0.12.1, which doesn't say \
         which tenant the work on the tags is for, so the tenants would share each tag; run \
         `cargo update -p redhaven-tenantry`, or move from `laravel-tenantry` to \
         `redhaven-tenantry` 0.12.1 or later"
    )]
    OldTenantry {
        /// The crate of the older Tenantry: `redhaven-tenantry` or `laravel-tenantry`.
        tenantry: &'static str,
    },
    /// An update or a delete of a tag of another tenant, or an update that moves a tag to another
    /// tenant. With a database for each tenant, a tag read in one tenant has the key of a row of
    /// another.
    #[error(
        "the update or the delete is of a tag of another tenant than the work's, or moves the tag \
         to another tenant; read the tag again in the work's tenant, and change it there"
    )]
    OtherTenant,
}
