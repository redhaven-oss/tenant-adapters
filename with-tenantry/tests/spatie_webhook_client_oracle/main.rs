//! The cross-tenant oracle of `redhaven-tenant-spatie-webhook-client`: random work of three
//! tenants and central, with Tenantry in each of its two modes. After each step, the oracle
//! compares the rows of each database, and what the step read, with its own record of what each
//! scope holds. The right result of a step is the calls of its own scope.
//!
//! A step can receive a webhook, now or 60 days ago; look up a call of an event, as a profile
//! does; find each call of the connection by its ID; save a job's error on each call of the
//! connection; prune the old calls; and delete a tenant with `tenants::delete`, which must leave
//! no call of the tenant.
//!
//! Each run has the same seed and the same steps. For another run, set
//! `TENANT_ADAPTERS_ORACLE_SEED`, and `TENANT_ADAPTERS_ORACLE_STEPS` for the steps of each mode:
//!
//! ```sh
//! TENANT_ADAPTERS_ORACLE_SEED=7 TENANT_ADAPTERS_ORACLE_STEPS=1000 \
//!   cargo test -p redhaven-tenant-adapters-with-tenantry --test spatie_webhook_client_oracle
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

use std::time::Instant;

use redhaven_tenantry::tenants;

use self::common::{Deployment, MODES, Mode, tenant_id};
use self::model::{Calls, Record, TENANTS};
use self::rng::Run;
use self::work::{Op, Seen, Step};

/// What `step` must read, and the record after it, from the record before it. Each step succeeds.
fn expected(step: &Step, record: &mut Record) -> Option<Seen> {
    let calls = record.of(step.scope);
    match step.op {
        Op::Receive(event) => {
            calls.receive(event.to_owned());
            None
        }
        Op::ReceiveOld(event) => {
            calls.receive(format!("{event} (old)"));
            None
        }
        Op::Exists(event) => Some(Seen::Names(vec![format!("{}", calls.has(event))])),
        Op::Find | Op::SpatieFind => Some(Seen::Names(calls.seen())),
        Op::SaveError => Some(Seen::Names(vec![format!("saved {}", calls.save_errors())])),
        Op::Prune | Op::SpatiePrune => Some(Seen::Names(vec![format!("pruned {}", calls.prune())])),
        Op::DeleteTenant => {
            *calls = Calls::default();
            None
        }
    }
}

/// What makes a step a finding, if anything does.
fn verdict(
    must_see: Option<&Seen>,
    result: &laravel::Result<Seen>,
    record: &Record,
    facts: &facts::Facts,
) -> Option<String> {
    let seen = match result {
        Err(error) => return Some(format!("it failed: {error}")),
        Ok(seen) => seen,
    };
    if let Some(must_see) = must_see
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
        "the databases hold what the record doesn't: {extra:?}, and lack what it has: {missing:?}"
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

async fn random(mode: Mode) -> laravel::Result<()> {
    let run = Run::from_env();
    let mut rng = run.rng(&format!("spatie_webhook_client {mode:?}"));
    create_tenants().await?;
    let started = Instant::now();
    let mut record = Record::default();
    let mut history: Vec<String> = Vec::new();
    for index in 0..run.steps {
        let step = work::generate(&mut rng);
        let must_see = expected(&step, &mut record);
        let result = Box::pin(step.execute()).await;
        let after = Box::pin(facts::read(mode)).await?;
        if let Some(finding) = verdict(must_see.as_ref(), &result, &record, &after) {
            let last: Vec<_> = history.iter().rev().take(12).rev().cloned().collect();
            panic!(
                "{run}, in {mode:?}: step {index}, {step}: {finding}\n  The steps before it:\n    {}",
                last.join("\n    ")
            );
        }
        history.push(format!("{index}: {step}"));
    }
    println!(
        "spatie_webhook_client in {mode:?}, {run}: {} steps, in {:.1?}",
        run.steps,
        started.elapsed()
    );
    Ok(())
}

#[laravel::test]
async fn random_work_of_spatie_s_webhook_client_stays_in_its_tenant() {
    for mode in MODES {
        let deployment = Deployment::new("wh_oracle", mode);
        deployment
            .run(deployment.app(|app| app), async || random(mode).await)
            .await;
    }
}
