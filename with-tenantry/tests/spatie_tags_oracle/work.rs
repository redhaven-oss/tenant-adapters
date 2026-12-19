//! The steps of the oracle: work of one scope through Spatie's `Tags`, the adapter's
//! `TenantTaggable` and `TenantTag`, and Tenantry's delete of a tenant.

use std::fmt;

use redhaven_tenant_spatie_tags::{TenantTag, TenantTaggable, TenantTags};
use redhaven_tenantry::{central, run, tenants};
use spatie_tags::{TagModel, Tags};

use super::known::Finding;
use super::model::{NAMES, NOTES, SCOPES, TENANTS, TYPES, label};
use super::rng::Rng;
use crate::common::tenant_id;

/// A step, in the scope `scope`: `""` is central.
#[derive(Clone, Debug)]
pub enum Op {
    /// Finds or creates the tag of the name and the type.
    Create(&'static str, Option<&'static str>),
    /// Gives the note the tags of the names and the type, and creates those that the scope lacks.
    Attach(i64, Vec<&'static str>, Option<&'static str>),
    /// Gives the note the tags of the names and the type in the place of each of its tags.
    Sync(i64, Vec<&'static str>, Option<&'static str>),
    /// Gives the note the tags of the names and the type in the place of its tags of the type.
    SyncType(i64, Vec<&'static str>, Option<&'static str>),
    /// Takes the tags of the names and the type from the note.
    Detach(i64, Vec<&'static str>, Option<&'static str>),
    /// Takes each tag from the note.
    DetachAll(i64),
    /// The tags that Spatie's `Tags::ordered` reads, in their order.
    Read,
    /// The tags of the note.
    ReadNote(i64),
    /// The types that the adapter's `TenantTag::types` reads.
    Types,
    /// The types that Spatie's own `Tags::types` reads.
    SpatieTypes,
    /// Reverses the order of the tags, through the adapter's `TenantTag::set_order`.
    Reverse,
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

/// Up to two of the names, at random, from `least` of them.
fn some_names(rng: &mut Rng, least: usize) -> Vec<&'static str> {
    let count = least + rng.below(3 - least);
    (0..count).map(|_| *rng.pick(&NAMES)).collect()
}

/// A random step.
pub fn generate(rng: &mut Rng) -> Step {
    let scope = *rng.pick(&SCOPES);
    let note = *rng.pick(&NOTES);
    let name = *rng.pick(&NAMES);
    let tag_type = *rng.pick(&TYPES);
    let weights = [10, 15, 6, 6, 8, 3, 10, 10, 5, 3, 4, 3];
    let mut op = match rng.weighted(&weights) {
        0 => Op::Create(name, tag_type),
        1 => Op::Attach(note, some_names(rng, 1), tag_type),
        2 => Op::Sync(note, some_names(rng, 0), tag_type),
        3 => Op::SyncType(note, some_names(rng, 0), tag_type),
        4 => Op::Detach(note, some_names(rng, 1), tag_type),
        5 => Op::DetachAll(note),
        6 => Op::Read,
        7 => Op::ReadNote(note),
        8 => Op::Types,
        9 => Op::SpatieTypes,
        10 => Op::Reverse,
        _ => Op::DeleteTenant,
    };
    let scope = match op {
        Op::DeleteTenant if scope.is_empty() => *rng.pick(&TENANTS),
        _ => scope,
    };
    if matches!(op, Op::SpatieTypes) && Finding::SpatieTypes.is_open() {
        op = Op::Types;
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

/// Spatie's `Tags` of the crate's model, in English.
fn tags() -> TenantTags {
    Tags::for_model::<TenantTag>("en").expect("`en` is a locale")
}

/// Each tag as the oracle names it, in the order of `found`.
fn labels(found: &[TenantTag]) -> Vec<String> {
    found
        .iter()
        .map(|tag| {
            let name = TenantTag::NAME.get(tag).0["en"]
                .as_str()
                .unwrap_or_default();
            label(name, tag.r#type.as_deref())
        })
        .collect()
}

/// Does `op` in the scope that the work is in.
async fn act(op: Op) -> laravel::Result<Seen> {
    let tags = tags();
    let note = |id: i64| TenantTaggable::new("note", id);
    match op {
        Op::Create(name, tag_type) => {
            tags.find_or_create(name, tag_type).await?;
        }
        Op::Attach(id, names, tag_type) => {
            note(id).attach_names(&tags, &names, tag_type).await?;
        }
        Op::Sync(id, names, tag_type) => {
            note(id).sync_names(&tags, &names, tag_type).await?;
        }
        Op::SyncType(id, names, tag_type) => {
            note(id)
                .sync_names_with_type(&tags, &names, tag_type)
                .await?;
        }
        Op::Detach(id, names, tag_type) => {
            note(id).detach_names(&tags, &names, tag_type).await?;
        }
        Op::DetachAll(id) => {
            note(id).detach_all().await?;
        }
        Op::Read => {
            let found = Tags::<TenantTag>::ordered().get().await?;
            return Ok(Seen::Names(labels(&found)));
        }
        Op::ReadNote(id) => {
            let mut seen = labels(&note(id).tags().get().await?);
            seen.sort_unstable();
            return Ok(Seen::Names(seen));
        }
        Op::Types => return Ok(Seen::Names(TenantTag::types().await?)),
        Op::SpatieTypes => return Ok(Seen::Names(Tags::<TenantTag>::types().await?)),
        Op::Reverse => {
            let found = Tags::<TenantTag>::ordered().get().await?;
            let ids: Vec<i64> = found.iter().rev().map(|tag| tag.id).collect();
            TenantTag::set_order(&ids).await?;
        }
        Op::DeleteTenant => unreachable!("`Step::execute` does {op:?} itself"),
    }
    Ok(Seen::Nothing)
}
