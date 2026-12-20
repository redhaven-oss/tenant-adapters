//! The open findings: forms of work that reach the webhook calls of another tenant in this version
//! of the adapter and of Spatie. The random work leaves out the forms of each finding in [`OPEN`].
//! A fix removes its entry, and the oracle checks its forms from then on.

/// A finding, by the forms of work that show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finding {
    /// Spatie's `WebhookCall::find`, which reads its table with no hook.
    SpatieFind,
    /// Spatie's `WebhookCall::prune`, which deletes from its table with no hook.
    SpatiePrune,
}

/// The open findings, each with its cause.
const OPEN: &[(Finding, &str)] = &[
    (
        Finding::SpatieFind,
        "Spatie's `WebhookCall::find` reads `webhook_calls` with no hook, so in one database it \
         finds the call of any tenant. The application finds with `TenantWebhookCall::find`. WC-2 \
         of ROADMAP.md.",
    ),
    (
        Finding::SpatiePrune,
        "Spatie's `WebhookCall::prune` deletes from `webhook_calls` with no hook, so in one \
         database it deletes the old calls of each tenant. The application prunes with \
         `TenantWebhookCall::prune`. WC-2 and WC-3 of ROADMAP.md.",
    ),
];

impl Finding {
    /// Whether the finding is open, so that the oracle leaves its forms out.
    pub fn is_open(self) -> bool {
        OPEN.iter().any(|(open, _)| *open == self)
    }
}
