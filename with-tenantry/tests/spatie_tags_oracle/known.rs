//! The open findings: forms of work that reach the tags of another tenant in this version of the
//! adapter and of Spatie. The random work leaves out the forms of each finding in [`OPEN`]. A fix
//! removes its entry, and the oracle checks its forms from then on.

/// A finding, by the forms of work that show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    /// Spatie's `Tags::types`, which reads its table with no hook.
    SpatieTypes,
}

/// The open findings, each with its cause.
const OPEN: &[(Finding, &str)] = &[(
    Finding::SpatieTypes,
    "Spatie's `Tags::types` reads `tags` through the table, not through `TagModel::query`, so in \
     one database it reads the types of each tenant. The application reads with \
     `TenantTag::types`. TG-3 of ROADMAP.md.",
)];

impl Finding {
    /// Whether the finding is open, so that the oracle leaves its forms out.
    pub fn is_open(self) -> bool {
        OPEN.iter().any(|(open, _)| *open == self)
    }
}
