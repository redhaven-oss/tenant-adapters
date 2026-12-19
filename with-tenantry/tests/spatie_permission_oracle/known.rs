//! The open findings: forms of work that reach the rows of another tenant in this version of the
//! adapter and of Spatie. The random work leaves out the forms of each finding in [`OPEN`]. A fix
//! removes its entry, and the oracle checks its forms from then on.

/// A finding, by the forms of work that show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    /// `Registrar::cached_permission_names`, the catalog of permission names.
    Catalog,
}

/// The open findings, each with its cause.
const OPEN: &[(Finding, &str)] = &[(
    Finding::Catalog,
    "Spatie keeps one catalog of permission names for every tenant, under one cache key. The \
     catalog that one tenant reads first is the one that the others read. The crate's \
     `TenantPermission::names` reads each tenant's own, and the oracle checks it as `Op::Names`.",
)];

impl Finding {
    /// Whether the finding is open, so that the oracle leaves its forms out.
    pub fn is_open(self) -> bool {
        OPEN.iter().any(|(open, _)| *open == self)
    }
}
