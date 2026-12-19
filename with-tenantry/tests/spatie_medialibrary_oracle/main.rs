//! The cross-tenant oracle of `redhaven-tenant-spatie-medialibrary`: random work of three tenants
//! and central, with Tenantry in each of its two modes. After each step, the oracle compares the
//! rows of each database, the files of the disk, and what the step read, with its own record of
//! what each scope holds. The right result of a step is the media of its own scope, or an error.
//!
//! A step can add, read, and remove media; read a page of every media item; reach a media item of
//! another scope by its key, or save one that another scope read; and delete a tenant with
//! `tenants::delete`, which must leave no row and no file of the tenant.
//!
//! Each run has the same seed and the same steps. For another run, set
//! `TENANT_ADAPTERS_ORACLE_SEED`, and `TENANT_ADAPTERS_ORACLE_STEPS` for the steps of each mode:
//!
//! ```sh
//! TENANT_ADAPTERS_ORACLE_SEED=7 TENANT_ADAPTERS_ORACLE_STEPS=1000 \
//!   cargo test -p redhaven-tenant-adapters-with-tenantry --test spatie_medialibrary_oracle
//! ```
//!
//! A failure prints both, the step, and the steps before it. [`known`] lists the open findings,
//! whose forms the oracle leaves out.

#[path = "../common/mod.rs"]
mod common;
mod facts;
mod known;
mod model;
#[path = "../oracle/rng.rs"]
mod rng;
mod work;

use std::path::Path;
use std::time::Instant;

use redhaven_tenantry::tenants;

use self::common::{Deployment, MODES, Mode, tenant_id};
use self::model::{Media, OWNERS, Record, TENANTS};
use self::rng::Run;
use self::work::{Expect, Op, Seen, Step};

/// What `step` must give, and the record after it, from the record before it.
fn expected(step: &Step, record: &mut Record) -> (Expect, Option<Seen>) {
    let media = record.of(step.scope);
    let expect = |ok: bool| if ok { Expect::Ok } else { Expect::Err };
    match step.op {
        Op::Add(owner, name) => {
            media.add(owner, name);
            (Expect::Ok, None)
        }
        Op::Remove(owner, name) => (expect(media.remove(owner, name)), None),
        Op::Read(owner) => (Expect::Ok, Some(Seen::Names(media.names_of(owner)))),
        Op::ReadMany => {
            let mut seen = Vec::new();
            for owner in OWNERS {
                let names = media.names_of(owner);
                seen.extend(names.into_iter().map(|name| format!("{owner}/{name}")));
            }
            (Expect::Ok, Some(Seen::Names(seen)))
        }
        Op::Page => (Expect::Ok, Some(Seen::Names(media.all()))),
        Op::FindOfAnother(_) | Op::RemoveOfAnother(_) => (Expect::Err, None),
        Op::SaveOfAnother(..) => (Expect::Ok, Some(Seen::Nothing)),
        Op::DeleteTenant => {
            *media = Media::default();
            (Expect::Ok, None)
        }
    }
}

/// What makes a step a finding, if anything does.
fn verdict(
    expect: Expect,
    must_see: Option<&Seen>,
    result: &laravel::Result<Seen>,
    record: &Record,
    facts: &facts::Facts,
) -> Option<String> {
    match (expect, result) {
        (Expect::Ok, Err(error)) => return Some(format!("it failed: {error}")),
        (Expect::Err, Ok(seen)) => return Some(format!("it succeeded, and read {seen:?}")),
        _ => {}
    }
    if let (Some(must_see), Ok(seen)) = (must_see, result)
        && seen != must_see
    {
        return Some(format!("it read {seen:?}, not {must_see:?}"));
    }
    let expected = record.facts();
    let extra: Vec<_> = facts.seen.difference(&expected).collect();
    let missing: Vec<_> = expected.difference(&facts.seen).collect();
    if extra.is_empty() && missing.is_empty() {
        return None;
    }
    Some(format!(
        "the databases and the disk hold what the record doesn't: {extra:?}, and lack what it has: \
         {missing:?}"
    ))
}

async fn create_tenants() -> laravel::Result<()> {
    for tenant in TENANTS {
        let domain = format!("{tenant}.test");
        tenants::create()
            .id(tenant_id(tenant))
            .domain(&domain)
            .await?;
    }
    Ok(())
}

async fn random(mode: Mode, disk: &Path) -> laravel::Result<()> {
    let run = Run::from_env();
    let mut rng = run.rng(&format!("spatie_medialibrary {mode:?}"));
    create_tenants().await?;
    let started = Instant::now();
    let mut record = Record::default();
    let mut history: Vec<String> = Vec::new();
    let (mut ok, mut err) = (0, 0);
    for index in 0..run.steps {
        let before = Box::pin(facts::read(mode, disk)).await?;
        let step = work::generate(&mut rng, &before);
        let (expect, must_see) = expected(&step, &mut record);
        let result = Box::pin(step.execute()).await;
        if result.is_ok() {
            ok += 1;
        } else {
            err += 1;
        }
        let after = Box::pin(facts::read(mode, disk)).await?;
        if let Some(finding) = verdict(expect, must_see.as_ref(), &result, &record, &after) {
            let last: Vec<_> = history.iter().rev().take(12).rev().cloned().collect();
            panic!(
                "{run}, in {mode:?}: step {index}, {step}: {finding}\n  The steps before it:\n    {}",
                last.join("\n    ")
            );
        }
        history.push(format!(
            "{index}: {step} -> {}",
            if result.is_ok() { "ok" } else { "error" }
        ));
    }
    println!(
        "spatie_medialibrary in {mode:?}, {run}: {ok} steps succeeded and {err} failed, in {:.1?}",
        started.elapsed()
    );
    Ok(())
}

#[laravel::test]
async fn random_work_of_spatie_s_library_stays_in_its_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("ml_oracle", mode);
        let disk = deployment.disk();
        deployment
            .run(deployment.app(|app| app), async || {
                random(mode, &disk).await
            })
            .await;
    }
}
