use laravel::db;
use laravel::model::Model;
use spatie_activitylog::{Activity, ModelActivityLog, ModelRef, Result};

use crate::model::{TenantActivity, table, tenant};
use crate::tenant::COLUMN;

/// A read of the work's tenant's activities, with the filters of Spatie's `ActivityQuery`.
///
/// Spatie's `ModelActivityLog::query` reads its table with no hook, so in one database it reads
/// the activities of each tenant. This query reads those of the work's tenant alone, in the same
/// order: by ascending key. It returns Spatie's `Activity`.
///
/// ```ignore
/// let logger = laravel::resolve::<ModelActivityLog<TenantActivity>>().await?;
/// let activities = TenantActivityQuery::default()
///     .for_model(&article)
///     .get(&logger)
///     .await?;
/// ```
#[derive(Clone, Debug, Default)]
#[must_use]
pub struct TenantActivityQuery {
    logs: Option<Vec<String>>,
    subject: Option<ModelRef>,
    causer: Option<ModelRef>,
    event: Option<String>,
    limit: Option<u64>,
    offset: u64,
}

impl TenantActivityQuery {
    /// Selects the activities of these logs. An empty list selects none.
    pub fn in_log(mut self, logs: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.logs = Some(logs.into_iter().map(Into::into).collect());
        self
    }

    /// Selects the activities of a subject, by its morph name and its key.
    pub fn for_subject(mut self, subject: ModelRef) -> Self {
        self.subject = Some(subject);
        self
    }

    /// Selects the activities of a model.
    pub fn for_model<M: Model>(self, subject: &M) -> Self {
        self.for_subject(ModelRef::of(subject))
    }

    /// Selects the activities of a causer, by its morph name and its key.
    pub fn caused_by(mut self, causer: ModelRef) -> Self {
        self.causer = Some(causer);
        self
    }

    /// Selects the activities that a model caused.
    pub fn caused_by_model<M: Model>(self, causer: &M) -> Self {
        self.caused_by(ModelRef::of(causer))
    }

    /// Selects the activities of one event.
    pub fn for_event(mut self, event: impl Into<String>) -> Self {
        self.event = Some(event.into());
        self
    }

    /// Reads this many activities at most.
    pub fn limit(mut self, limit: u64) -> Self {
        self.limit = Some(limit);
        self
    }

    /// Skips this many activities.
    pub fn offset(mut self, offset: u64) -> Self {
        self.offset = offset;
        self
    }

    /// Reads the activities of the work's tenant, from the logger's table and connection.
    ///
    /// # Errors
    ///
    /// The crate's [`Error`](crate::Error), in Spatie's `Error::Framework`, when the work has no
    /// tenant to read for. Spatie's error, when the read fails.
    pub async fn get(&self, logger: &ModelActivityLog<TenantActivity>) -> Result<Vec<Activity>> {
        let tenant = tenant()?;
        let mut query =
            table(logger.config()).filter(db::col(COLUMN).eq(tenant.as_str().to_owned()));
        if let Some(logs) = &self.logs {
            query = query.filter(db::col("log_name").is_in(logs.clone()));
        }
        for (name, reference) in [("subject", &self.subject), ("causer", &self.causer)] {
            if let Some(reference) = reference {
                query = query
                    .filter(db::col(format!("{name}_type")).eq(reference.kind.clone()))
                    .filter(db::col(format!("{name}_id")).eq(reference.id.clone()));
            }
        }
        if let Some(event) = &self.event {
            query = query.filter(db::col("event").eq(event.clone()));
        }
        if let Some(limit) = self.limit {
            query = query.limit(limit);
        }
        let columns: Vec<_> = Activity::META
            .columns
            .iter()
            .map(|column| column.name)
            .collect();
        Ok(query
            .select(columns)
            .order_by("id")
            .offset(self.offset)
            .get::<Activity>()
            .await?)
    }
}
