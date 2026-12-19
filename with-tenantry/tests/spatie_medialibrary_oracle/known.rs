//! The open findings: forms of work that reach the media of another tenant in this version of the
//! adapter and of Spatie. The random work leaves out the forms of each finding in [`OPEN`]. A fix
//! removes its entry, and the oracle checks its forms from then on.

/// A finding, by the forms of work that show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    /// `TenantRepository::page`, the read that Spatie's maintenance commands page through.
    Page,
}

/// The open findings, each with its cause. None is open.
const OPEN: &[(Finding, &str)] = &[];

impl Finding {
    /// Whether the finding is open, so that the oracle leaves its forms out.
    pub fn is_open(self) -> bool {
        OPEN.iter().any(|(open, _)| *open == self)
    }
}
