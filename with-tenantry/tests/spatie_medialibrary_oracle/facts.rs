//! The rows of `media` in each database, and the files of the disk, read as facts that
//! `model::Record::facts` names the same way.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use laravel::db;
use redhaven_tenantry::{central, run};

use super::model::TENANTS;
use crate::common::{Mode, tenant_id};

/// The facts of each database and of the disk, and the key of each media item, by the database
/// that holds it and its tenant. A key names a row of its own database alone. `""` is the
/// application's database.
#[derive(Debug, Default)]
pub struct Facts {
    pub mode: Option<Mode>,
    pub seen: BTreeSet<String>,
    pub keys: BTreeMap<(String, String), Vec<i64>>,
}

impl Facts {
    /// The database that holds the rows of `scope`.
    pub fn database_of(&self, scope: &str) -> String {
        match self.mode {
            Some(Mode::DatabaseForEachTenant) => scope.to_owned(),
            _ => String::new(),
        }
    }
}

/// A row of `media`: its key, its tenant, its owner's key, its file name, and its file's path.
struct Row {
    id: i64,
    tenant: String,
    owner: i64,
    name: String,
    path: String,
}

async fn rows_here() -> laravel::Result<Vec<(i64, String, serde_json::Value)>> {
    db::table("media")
        .select(["id", "tenant_id", "data"])
        .get()
        .await
}

/// The rows of the database where `of` keeps its rows: `None` for the application's database.
async fn read_one(of: Option<&str>) -> laravel::Result<Vec<Row>> {
    let rows = match of {
        None => central(rows_here).await?,
        Some(tenant) => run(tenant_id(tenant), rows_here).await?,
    };
    Ok(rows
        .into_iter()
        .map(|(id, tenant, data)| {
            let data = match data {
                serde_json::Value::String(text) => serde_json::from_str(&text).unwrap(),
                data => data,
            };
            Row {
                id,
                tenant,
                owner: data["owner"]["id"].as_i64().unwrap(),
                name: data["file_name"].as_str().unwrap().to_owned(),
                path: data["original_path"].as_str().unwrap().to_owned(),
            }
        })
        .collect())
}

/// The path of each file under `root`, from `root`.
fn files(root: &Path, under: &Path, into: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(under) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(root, &path, into);
        } else {
            let relative = path.strip_prefix(root).unwrap();
            into.insert(relative.to_string_lossy().into_owned());
        }
    }
}

/// The tenant whose directory holds `path`: `""` for a path outside `tenants/`.
fn directory_of(path: &str) -> String {
    path.strip_prefix("tenants/")
        .and_then(|rest| rest.split_once('/'))
        .map_or(String::new(), |(tenant, _)| tenant.to_owned())
}

/// The facts of each database of the deployment, and of its disk at `disk`. A row of a database
/// that isn't its tenant's names the database. A file that no row names is an orphan.
pub async fn read(mode: Mode, disk: &Path) -> laravel::Result<Facts> {
    let mut facts = Facts {
        mode: Some(mode),
        ..Facts::default()
    };
    let mut databases = vec![(String::new(), read_one(None).await?)];
    if mode == Mode::DatabaseForEachTenant {
        for tenant in TENANTS {
            databases.push((tenant.to_owned(), read_one(Some(tenant)).await?));
        }
    }
    let mut on_disk = BTreeSet::new();
    files(disk, disk, &mut on_disk);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut named = BTreeSet::new();
    for (database, rows) in &databases {
        for row in rows {
            let item = format!("{}/{}/{}", row.tenant, row.owner, row.name);
            let place = if mode == Mode::OneDatabase || *database == row.tenant {
                String::new()
            } else {
                format!(" in the database of {database:?}")
            };
            *counts.entry(format!("media {item}{place}")).or_default() += 1;
            if on_disk.contains(&row.path) {
                let directory = directory_of(&row.path);
                *counts
                    .entry(format!("file {item} in {directory:?}{place}"))
                    .or_default() += 1;
            }
            named.insert(row.path.clone());
            facts
                .keys
                .entry((database.clone(), row.tenant.clone()))
                .or_default()
                .push(row.id);
        }
    }
    for (fact, count) in counts {
        facts.seen.insert(format!("{count} {fact}"));
    }
    for orphan in on_disk.difference(&named) {
        facts.seen.insert(format!("orphan file {orphan}"));
    }
    Ok(facts)
}
