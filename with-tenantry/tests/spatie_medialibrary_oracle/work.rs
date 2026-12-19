//! The steps of the oracle: work of one scope through Spatie's library and the adapter's
//! repository, and Tenantry's delete of a tenant.

use std::fmt;

use laravel::container::Inject;
use redhaven_tenant_spatie_medialibrary::TenantRepository;
use redhaven_tenantry::{central, run, tenants};
use spatie_medialibrary::{MediaLibrary, ModelRef, Repository};

use super::facts::Facts;
use super::known::Finding;
use super::model::{NAMES, OWNERS, SCOPES, TENANTS};
use super::rng::Rng;
use crate::common::tenant_id;

/// A step, in the scope `scope`: `""` is central.
#[derive(Clone, Debug)]
pub enum Op {
    /// Adds a file to the owner's collection `files`.
    Add(i64, &'static str),
    /// Spatie's `delete_media` of the owner's first item of the name.
    Remove(i64, &'static str),
    /// The file names of the owner's media.
    Read(i64),
    /// The file names of the media of each owner, in one read.
    ReadMany,
    /// The first page of each media item, as Spatie's maintenance commands read it.
    Page,
    /// The key of a media item of another scope, found by its key.
    FindOfAnother(i64),
    /// The key of a media item of another scope, deleted by its key.
    RemoveOfAnother(i64),
    /// A media item that another scope read, renamed and saved in this one.
    SaveOfAnother(&'static str, i64),
    /// Tenantry's `tenants::delete`, then a create of the same ID.
    DeleteTenant,
}

/// What a step must give: success, or an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    Ok,
    Err,
}

/// What a step returned: nothing, or the names that a read saw.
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

/// A random step. A step by a key of another scope needs a row of another scope, so without one
/// it is a read.
pub fn generate(rng: &mut Rng, facts: &Facts) -> Step {
    let scope = *rng.pick(&SCOPES);
    let owner = *rng.pick(&OWNERS);
    let name = *rng.pick(&NAMES);
    let weights = [20, 10, 15, 5, 5, 5, 5, 5, 1];
    let mut op = match rng.weighted(&weights) {
        0 => Op::Add(owner, name),
        1 => Op::Remove(owner, name),
        2 => Op::Read(owner),
        3 => Op::ReadMany,
        4 => Op::Page,
        5 => of_another(rng, scope, facts).map_or(Op::Read(owner), Op::FindOfAnother),
        6 => of_another(rng, scope, facts).map_or(Op::Read(owner), Op::RemoveOfAnother),
        7 => {
            let others: Vec<&str> = SCOPES.into_iter().filter(|other| *other != scope).collect();
            Op::SaveOfAnother(rng.pick(&others), owner)
        }
        _ => Op::DeleteTenant,
    };
    let scope = match op {
        Op::DeleteTenant if scope.is_empty() => *rng.pick(&TENANTS),
        _ => scope,
    };
    if matches!(op, Op::Page) && Finding::Page.is_open() {
        op = Op::Read(owner);
    }

    Step { scope, op }
}

/// The key of a media item of another scope, in the database of `scope`. With a database for each
/// tenant, the database of a scope holds no row of another, so there is none.
fn of_another(rng: &mut Rng, scope: &str, facts: &Facts) -> Option<i64> {
    let database = facts.database_of(scope);
    let others: Vec<i64> = facts
        .keys
        .iter()
        .filter(|((held_in, tenant), _)| *held_in == database && tenant != scope)
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect();
    (!others.is_empty()).then(|| *rng.pick(&others))
}

async fn library() -> laravel::Result<Inject<MediaLibrary>> {
    laravel::resolve::<MediaLibrary>().await
}

fn owner(id: i64) -> ModelRef {
    ModelRef::new("note", id)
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
        match self.op.clone() {
            Op::SaveOfAnother(other, id) => {
                let read = within(other, async move {
                    let media = library().await?.get_media(&owner(id), "files").await?;
                    Ok(media.into_iter().next())
                })
                .await?;
                let Some(mut media) = read else {
                    return Ok(Seen::Nothing);
                };
                "renamed".clone_into(&mut media.name);
                within(scope, async move {
                    match library().await?.save(&mut media).await {
                        Ok(()) => Ok(Seen::Names(vec![format!("saved {}", media.id)])),
                        Err(_) => Ok(Seen::Nothing),
                    }
                })
                .await
            }
            Op::DeleteTenant => {
                tenants::delete(tenant_id(scope)).await?;
                let domain = format!("{scope}.test");
                tenants::create()
                    .id(tenant_id(scope))
                    .domain(&domain)
                    .await?;
                Ok(Seen::Nothing)
            }
            op => within(scope, act(op)).await,
        }
    }
}

/// Does `op` in the scope that the work is in.
async fn act(op: Op) -> laravel::Result<Seen> {
    let library = library().await?;
    let names = |media: Vec<spatie_medialibrary::Media>| {
        let mut names: Vec<_> = media.into_iter().map(|media| media.file_name).collect();
        names.sort_unstable();
        names
    };
    match op {
        Op::Add(id, name) => {
            library
                .add_media_from_bytes(&owner(id), name, name.as_bytes())
                .to_media_collection("files", None)
                .await?;
        }
        Op::Remove(id, name) => {
            let media = library.get_media(&owner(id), "files").await?;
            let mut found: Vec<_> = media
                .iter()
                .filter(|media| media.file_name == name)
                .collect();
            found.sort_by_key(|media| media.id);
            let first = found
                .first()
                .ok_or_else(|| laravel::Error::msg(format!("no item {name} of {id}")))?;
            library.delete_media(first.id).await?;
        }
        Op::Read(id) => {
            return Ok(Seen::Names(names(
                library.get_media(&owner(id), "files").await?,
            )));
        }
        Op::ReadMany => {
            let owners = OWNERS.map(owner);
            let mut seen = Vec::new();
            for (id, media) in OWNERS
                .iter()
                .zip(library.get_media_for_owners(&owners, "files").await?)
            {
                seen.extend(names(media).into_iter().map(|name| format!("{id}/{name}")));
            }
            return Ok(Seen::Names(seen));
        }
        Op::Page => {
            let media = TenantRepository.page(0).await?;
            let mut seen: Vec<_> = media
                .into_iter()
                .map(|media| format!("{}/{}", key(&media.owner), media.file_name))
                .collect();
            seen.sort_unstable();
            return Ok(Seen::Names(seen));
        }
        Op::FindOfAnother(key) => {
            let found = library.find(key).await?;
            return Ok(Seen::Names(vec![found.file_name]));
        }
        Op::RemoveOfAnother(key) => {
            library.delete_media(key).await?;
        }
        Op::SaveOfAnother(..) | Op::DeleteTenant => {
            unreachable!("`Step::execute` does {op:?} itself")
        }
    }
    Ok(Seen::Nothing)
}

/// The key of `owner`, as the oracle names it.
fn key(owner: &ModelRef) -> String {
    serde_json::to_value(&owner.id).unwrap().to_string()
}
