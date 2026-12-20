//! The rows of `webhook_calls` in each database, read as facts that `model::Record::facts` names
//! the same way.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use redhaven_tenantry::{central, run};
use serde_json::Value;

use super::model::{TENANTS, named};
use crate::common::{Mode, tenant_id};

/// The facts of each database. `""` is the application's database.
#[derive(Debug, Default)]
pub struct Facts {
    pub seen: BTreeSet<String>,
}

/// A row of `webhook_calls`.
#[derive(db::FromRow)]
pub struct Row {
    pub tenant_id: String,
    pub id: i64,
    #[db(json)]
    pub payload: Value,
    #[db(json)]
    pub exception: Option<Value>,
}

impl Row {
    pub fn event(&self) -> &str {
        self.payload["event"].as_str().unwrap_or_default()
    }
}

/// Each row of `webhook_calls` on the default connection, with no scope.
pub async fn rows_here() -> laravel::Result<Vec<Row>> {
    db::table("webhook_calls").get().await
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
        for row in rows {
            let place = if mode == Mode::OneDatabase || database == &row.tenant_id {
                String::new()
            } else {
                format!(" in the database of {database:?}")
            };
            let call = named(row.event(), row.exception.is_some());
            *counts
                .entry(format!("call {}/{call}{place}", row.tenant_id))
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
