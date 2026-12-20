//! The rows of `tags` and `taggables` in each database, read as facts that
//! `model::Record::facts` names the same way.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db;
use redhaven_tenant_spatie_tags::TenantTag;
use redhaven_tenantry::{central, run};
use spatie_tags::TagModel;

use super::model::{TENANTS, label};
use crate::common::{Mode, tenant_id};

/// The facts of each database. `""` is the application's database.
#[derive(Debug, Default)]
pub struct Facts {
    pub seen: BTreeSet<String>,
}

/// The rows of one database: each tag, and each assignment as its tag's key, its owner's type, and
/// its owner's key.
type Rows = (Vec<TenantTag>, Vec<(i64, String, i64)>);

async fn rows_here() -> laravel::Result<Rows> {
    let tags = TenantTag::query().get().await?;
    let assignments = db::table("taggables")
        .select(["tag_id", "taggable_type", "taggable_id"])
        .get()
        .await?;
    Ok((tags, assignments))
}

/// The rows of the database where `of` keeps its rows: `None` for the application's database.
async fn read_one(of: Option<&str>) -> laravel::Result<Rows> {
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
    for (database, (tags, assignments)) in &databases {
        let place = |tenant: &str| {
            if mode == Mode::OneDatabase || database == tenant {
                String::new()
            } else {
                format!(" in the database of {database:?}")
            }
        };
        let mut labels = BTreeMap::new();
        for tag in tags {
            let name = TenantTag::NAME.get(tag).0["en"]
                .as_str()
                .unwrap_or_default();
            let label = label(name, tag.r#type.as_deref());
            let order = tag
                .order_column
                .map_or_else(|| "with no order".to_owned(), |order| format!("#{order}"));
            let tenant = &tag.tenant_id;
            let place = place(tenant);
            *counts
                .entry(format!("tag {tenant}/{label} {order}{place}"))
                .or_default() += 1;
            labels.insert(tag.id, (tenant.clone(), label));
        }
        for (tag_id, owner, note) in assignments {
            let fact = match labels.get(tag_id) {
                Some((tenant, label)) if owner == "note" => {
                    format!("assignment {tenant}/{note}/{label}{}", place(tenant))
                }
                Some((tenant, label)) => format!("assignment {tenant}/{owner} {note}/{label}"),
                None => format!("assignment of the missing tag {tag_id} in {database:?}"),
            };
            *counts.entry(fact).or_default() += 1;
        }
    }
    Ok(Facts {
        seen: counts
            .into_iter()
            .map(|(fact, count)| format!("{count} {fact}"))
            .collect(),
    })
}
