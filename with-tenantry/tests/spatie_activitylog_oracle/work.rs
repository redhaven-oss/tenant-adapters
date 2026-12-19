//! The steps of the oracle: work of one scope through Spatie's logger, its observers, and the
//! adapter's query, and Tenantry's delete of a tenant.

use std::fmt;

use laravel::model::create;
use laravel::time::SignedDuration;
use redhaven_tenant_spatie_activitylog::{TenantActivity, TenantActivityQuery};
use redhaven_tenantry::{central, run, tenants};
use spatie_activitylog::{ActivityQuery, ModelActivityLog, ModelRef};

use super::known::Finding;
use super::model::{NAMES, SCOPES, SUBJECTS, TENANTS};
use super::rng::Rng;
use crate::common::{Post, tenant_id};

/// A step, in the scope `scope`: `""` is central.
#[derive(Clone, Debug)]
pub enum Op {
    /// Logs the activity of the name on the note.
    Log(i64, &'static str),
    /// Logs the activity of the name on the note, 30 days ago.
    LogOld(i64, &'static str),
    /// Creates a post, whose observer logs `created`.
    Create,
    /// The activities that the adapter's query reads.
    Read,
    /// The activities of the note that the adapter's query reads.
    ReadSubject(i64),
    /// The activities that Spatie's own query reads.
    SpatieRead,
    /// Spatie's clean of the activities older than 7 days.
    Clean,
    /// Tenantry's `tenants::delete`, then a create of the same ID.
    DeleteTenant,
}

/// What a step returned: nothing, or what a read saw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Nothing,
    Names(Vec<String>),
}

pub struct Step {
    pub scope: &'static str,
    pub op: Op,
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scope = if self.scope.is_empty() {
            "central"
        } else {
            self.scope
        };
        write!(formatter, "{:?} in {scope}", self.op)
    }
}

/// A random step.
pub fn generate(rng: &mut Rng) -> Step {
    let scope = *rng.pick(&SCOPES);
    let subject = *rng.pick(&SUBJECTS);
    let name = *rng.pick(&NAMES);
    let weights = [20, 8, 8, 10, 10, 5, 5, 1];
    let mut op = match rng.weighted(&weights) {
        0 => Op::Log(subject, name),
        1 => Op::LogOld(subject, name),
        2 => Op::Create,
        3 => Op::Read,
        4 => Op::ReadSubject(subject),
        5 => Op::SpatieRead,
        6 => Op::Clean,
        _ => Op::DeleteTenant,
    };
    let scope = match op {
        Op::DeleteTenant if scope.is_empty() => *rng.pick(&TENANTS),
        _ => scope,
    };
    if matches!(op, Op::SpatieRead) && Finding::SpatieQuery.is_open() {
        op = Op::Read;
    }

    Step { scope, op }
}

/// Runs `work` in `scope`, as Tenantry runs it.
async fn within<T>(
    scope: &'static str,
    work: impl Future<Output = laravel::Result<T>>,
) -> laravel::Result<T> {
    let work = Box::pin(work);
    if scope.is_empty() {
        Box::pin(central(|| work)).await
    } else {
        Box::pin(run(tenant_id(scope), || work)).await
    }
}

impl Step {
    pub async fn execute(&self) -> laravel::Result<Seen> {
        let scope = self.scope;
        if let Op::DeleteTenant = self.op {
            tenants::delete(tenant_id(scope)).await?;
            let domain = format!("{scope}.test");
            tenants::create()
                .id(tenant_id(scope))
                .domain(&domain)
                .await?;
            return Ok(Seen::Nothing);
        }
        within(scope, act(self.op.clone())).await
    }
}

/// An activity as the oracle names it: `subject/description`.
fn seen(activities: impl IntoIterator<Item = (Option<String>, Option<String>, String)>) -> Seen {
    let mut seen: Vec<_> = activities
        .into_iter()
        .map(|(kind, id, description)| {
            let subject = match kind.as_deref() {
                Some("post") => "0".to_owned(),
                _ => id.unwrap_or_default(),
            };
            format!("{subject}/{description}")
        })
        .collect();
    seen.sort_unstable();
    Seen::Names(seen)
}

/// Does `op` in the scope that the work is in.
async fn act(op: Op) -> laravel::Result<Seen> {
    let logger = laravel::resolve::<ModelActivityLog<TenantActivity>>().await?;
    let note = |id: i64| ModelRef::new("note", id);
    let read = async |query: TenantActivityQuery| -> laravel::Result<Seen> {
        let activities = query.get(&logger).await?;
        Ok(seen(activities.into_iter().map(|activity| {
            let id = activity.subject_id.map(String::from);
            (activity.subject_type, id, activity.description)
        })))
    };
    match op {
        Op::Log(id, name) => {
            logger.activity().performed_on(note(id)).log(name).await?;
        }
        Op::LogOld(id, name) => {
            let long_ago = laravel::now()
                .checked_sub(SignedDuration::from_hours(24 * 30))
                .map_err(|error| laravel::Error::msg(error.to_string()))?
                .timestamp();
            logger
                .activity()
                .performed_on(note(id))
                .created_at(long_ago)
                .log(format!("{name} (old)"))
                .await?;
        }
        Op::Create => {
            create!(Post { title: "post" }).await?;
        }
        Op::Read => return read(TenantActivityQuery::default()).await,
        Op::ReadSubject(id) => {
            return read(TenantActivityQuery::default().for_subject(note(id))).await;
        }
        Op::SpatieRead => {
            let activities = logger.query(&ActivityQuery::default()).await?;
            return Ok(seen(activities.into_iter().map(|activity| {
                let id = activity.subject_id.map(String::from);
                (activity.subject_type, id, activity.description)
            })));
        }
        Op::Clean => {
            let cleaned = logger.clean(7, None).await?;
            return Ok(Seen::Names(vec![format!("cleaned {cleaned}")]));
        }
        Op::DeleteTenant => unreachable!("`Step::execute` does {op:?} itself"),
    }
    Ok(Seen::Nothing)
}
