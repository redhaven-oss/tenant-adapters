//! The rows of `activity_log` in each database, read as facts that `model::Record::facts` names
//! the same way.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use redhaven_tenantry::{central, run};

use super::model::TENANTS;
use crate::common::{Mode, tenant_id};

/// The facts of each database. `""` is the application's database.
#[derive(Debug, Default)]
pub struct Facts {
    pub seen: BTreeSet<String>,
}

type Row = (String, Option<String>, Option<String>, String);

async fn rows_here() -> laravel::Result<Vec<Row>> {
    db::table("activity_log")
        .select(["tenant_id", "subject_type", "subject_id", "description"])
        .get()
        .await
}

/// The rows of the database where `of` keeps its rows: `None` for the application's database.
async fn read_one(of: Option<&str>) -> laravel::Result<Vec<Row>> {
    match of {
        None => central(rows_here).await,
        Some(tenant) => run(tenant_id(tenant), rows_here).await,
    }
}

/// The facts of each database of the deployment. A row of a database that isn't its tenant's
/// names the database.
pub async fn read(mode: Mode) -> laravel::Result<Facts> {
    let mut databases = vec![(String::new(), read_one(None).await?)];
    if mode == Mode::DatabaseForEachTenant {
        for tenant in TENANTS {
            databases.push((tenant.to_owned(), read_one(Some(tenant)).await?));
        }
    }
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (database, rows) in &databases {
        for (tenant, kind, id, description) in rows {
            let subject = match kind.as_deref() {
                Some("post") => "0".to_owned(),
                _ => id.clone().unwrap_or_default(),
            };
            let place = if mode == Mode::OneDatabase || database == tenant {
                String::new()
            } else {
                format!(" in the database of {database:?}")
            };
            *counts
                .entry(format!("activity {tenant}/{subject}/{description}{place}"))
                .or_default() += 1;
        }
    }
    Ok(Facts {
        seen: counts
            .into_iter()
            .map(|(fact, count)| format!("{count} {fact}"))
            .collect(),
    })
}
