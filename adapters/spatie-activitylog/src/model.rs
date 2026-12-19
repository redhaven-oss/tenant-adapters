use laravel::db::{self, Builder};
use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;
use spatie_activitylog::{
    Activity, ActivityDraft, ActivityRecord, Config, Error as ActivityError, ModelKey, Result,
};

use crate::tenant::{COLUMN, Tenant};

/// An activity of one tenant, in the table `activity_log`.
///
/// It is Spatie's `Activity`, with the column `tenant_id`. Spatie's logger writes it through
/// `ActivityRecord`: give Spatie's provider this model, with
/// `spatie_activitylog::service_provider_with_model::<TenantActivity>()`, and observe each model
/// with `spatie_activitylog::observe_with_model::<M, TenantActivity>`.
///
/// Each insert writes the work's tenant. Each clean deletes the activities of the work's tenant
/// alone. Read them with [`TenantActivityQuery`](crate::TenantActivityQuery).
#[model(table = "activity_log")]
pub struct TenantActivity {
    /// The key.
    pub id: i64,
    /// The ID of the activity's tenant. It is empty for an activity of no tenant.
    pub tenant_id: String,
    /// The activity's log, if it names one.
    pub log_name: Option<String>,
    /// What happened.
    pub description: String,
    /// The morph name of the activity's subject.
    pub subject_type: Option<String>,
    /// The subject's key.
    pub subject_id: Option<ModelKey>,
    /// The morph name of the activity's causer.
    pub causer_type: Option<String>,
    /// The causer's key.
    pub causer_id: Option<ModelKey>,
    /// The model event, or the application's own event.
    pub event: Option<String>,
    /// The new attributes and the old values of a model event.
    pub attribute_changes: Value,
    /// The application's properties.
    pub properties: Value,
    /// When the activity was logged.
    pub created_at: Timestamp,
    /// When the activity was last written.
    pub updated_at: Timestamp,
}

impl ActivityRecord for TenantActivity {
    async fn insert_activity(config: &Config, activity: &ActivityDraft) -> Result<i64> {
        let tenant = tenant()?;
        if activity.extra.contains_key(COLUMN) {
            return Err(ActivityError::ReservedColumn(COLUMN.to_owned()));
        }
        let mut written = activity.clone();
        written
            .extra
            .insert(COLUMN.to_owned(), tenant.as_str().into());
        <Activity as ActivityRecord>::insert_activity(config, &written).await
    }

    async fn clean_activities(
        config: &Config,
        cutoff: Timestamp,
        log: Option<&str>,
    ) -> Result<u64> {
        let tenant = tenant()?;
        let mut query = table(config)
            .filter(db::col(COLUMN).eq(tenant.as_str().to_owned()))
            .filter(db::col("created_at").lt(cutoff));
        if let Some(log) = log {
            query = query.filter(db::col("log_name").eq(log.to_owned()));
        }
        Ok(query.delete().await?)
    }
}

pub(crate) fn tenant() -> Result<Tenant> {
    Tenant::of_the_work().map_err(|error| ActivityError::Framework(error.into()))
}

pub(crate) fn table(config: &Config) -> Builder {
    let query = db::table(config.table_name.clone());
    match &config.database_connection {
        Some(connection) => query.connection(connection.clone()),
        None => query,
    }
}
