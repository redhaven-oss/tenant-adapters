//! A program without a tenancy package, as most applications are. No crate of this test binary
//! submits a `Tenancy`. The binary enters a tenant itself, as no tenancy package would.

mod common;

use common::deployment::Deployment;
use common::*;
use laravel::config::database::ConnectionConfig;
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::SignedDuration;
use redhaven_tenant_contract::Current;
use redhaven_tenant_spatie_activitylog::{TenantActivity, TenantActivityQuery};
use spatie_activitylog::{Activity, ActivityQuery, ActivityRecord, ModelActivityLog};

laravel::db::migrations!(fn spatie_migrations = "tests/spatie_migrations");

#[test]
fn the_program_has_no_tenancy_package_and_still_names_the_tenant_tables() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert!(redhaven_tenant_contract::tenancy().is_none());
    assert_eq!(tables, [("activity_log", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_only_work_in_a_tenant_has_a_tenant() -> laravel::Result<()> {
    for (scope, description) in [
        (tenant("acme"), "acme"),
        (Current::Central, "central"),
        (Current::Outside, "outside"),
    ] {
        redhaven_tenant_contract::enter(scope, log(1, description)).await?;
    }

    assert_eq!(
        rows().await?,
        [row("", "central"), row("", "outside"), row("acme", "acme")]
    );
    let seen = [
        redhaven_tenant_contract::enter(tenant("acme"), descriptions()).await?,
        redhaven_tenant_contract::enter(Current::Central, descriptions()).await?,
        redhaven_tenant_contract::enter(Current::Outside, descriptions()).await?,
    ];
    let none = vec!["central".to_owned(), "outside".to_owned()];
    assert_eq!(seen, [vec!["acme".to_owned()], none.clone(), none]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn without_a_tenancy_package_a_tenant_s_id_still_has_1_to_63_characters()
-> laravel::Result<()> {
    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = redhaven_tenant_contract::enter(tenant(&id), log(1, "invalid"))
            .await
            .expect_err("the ID is invalid");
        assert!(
            matches!(adapter(&error), AdapterError::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
    }
    assert_eq!(count("activity_log").await?, 0);
    Ok(())
}

/// What the script reads.
#[derive(Clone, Copy)]
enum Filter {
    All,
    Log(&'static str),
    Subject(i64),
    Causer(i64),
    Event(&'static str),
    Page { offset: u64, limit: u64 },
}

impl Filter {
    fn spatie(self) -> ActivityQuery {
        let query = ActivityQuery::default();
        match self {
            Self::All => query,
            Self::Log(name) => query.in_log([name]),
            Self::Subject(id) => query.for_subject(article(id)),
            Self::Causer(id) => query.caused_by(article(id)),
            Self::Event(event) => query.for_event(event),
            Self::Page { offset, limit } => query.offset(offset).limit(limit),
        }
    }

    fn crate_s(self) -> TenantActivityQuery {
        let query = TenantActivityQuery::default();
        match self {
            Self::All => query,
            Self::Log(name) => query.in_log([name]),
            Self::Subject(id) => query.for_subject(article(id)),
            Self::Causer(id) => query.caused_by(article(id)),
            Self::Event(event) => query.for_event(event),
            Self::Page { offset, limit } => query.offset(offset).limit(limit),
        }
    }
}

/// A model of activities that the script logs with, and reads: Spatie's with its own query, and
/// the crate's with its query.
trait Reads: ActivityRecord {
    /// Whether the table has the tenant column.
    const TENANTS: bool;

    async fn read(
        logger: &ModelActivityLog<Self>,
        filter: Filter,
    ) -> spatie_activitylog::Result<Vec<Activity>>;
}

impl Reads for Activity {
    const TENANTS: bool = false;

    async fn read(
        logger: &ModelActivityLog<Self>,
        filter: Filter,
    ) -> spatie_activitylog::Result<Vec<Activity>> {
        logger.query(&filter.spatie()).await
    }
}

impl Reads for TenantActivity {
    const TENANTS: bool = true;

    async fn read(
        logger: &ModelActivityLog<Self>,
        filter: Filter,
    ) -> spatie_activitylog::Result<Vec<Activity>> {
        filter.crate_s().get(logger).await
    }
}

/// An activity as text: each part that two runs of the same work share. Its key counts from
/// `first`, the key of the run's first activity, because a sequence of PostgreSQL keeps its value
/// after the test's transaction. The times are new in each run.
fn seen(activity: &Activity, first: i64) -> String {
    format!(
        "{} {:?} {} {:?} {:?} {:?} {:?} {:?} {} {}",
        activity.id - first + 1,
        activity.log_name,
        activity.description,
        activity.subject_type,
        activity.subject_id.as_deref(),
        activity.causer_type,
        activity.causer_id.as_deref(),
        activity.event,
        activity.attribute_changes,
        activity.properties,
    )
}

/// The same work through the application's logger of `M`: what each step returns, as text.
async fn script<M: Reads>() -> spatie_activitylog::Result<Vec<String>> {
    let logger = laravel::resolve::<ModelActivityLog<M>>().await?;
    let long_ago = laravel::now()
        .checked_sub(SignedDuration::from_hours(24 * 30))
        .unwrap()
        .timestamp();
    let first = logger
        .activity()
        .in_log("audit")
        .performed_on(article(1))
        .caused_by(article(9))
        .with_property("count", 1)
        .log("published :properties.count")
        .await?
        .unwrap();
    logger
        .activity()
        .performed_on(article(2))
        .event("edited")
        .created_at(long_ago)
        .log("edited :subject.id")
        .await?;
    logger
        .activity()
        .caused_by_anonymous()
        .log("anonymous")
        .await?;
    let mut created = create!(Article { title: "One" }).await?;
    update!(created { title: "Two" }).await?;
    created.delete().await?;

    let mut seen_by = Vec::new();
    for filter in [
        Filter::All,
        Filter::Log("audit"),
        Filter::Subject(1),
        Filter::Causer(9),
        Filter::Event("updated"),
        Filter::Page {
            offset: 1,
            limit: 2,
        },
    ] {
        let activities = M::read(&logger, filter).await?;
        let texts: Vec<_> = activities
            .iter()
            .map(|activity| seen(activity, first))
            .collect();
        seen_by.push(format!("{texts:?}"));
    }
    seen_by.push(format!("cleaned {}", logger.clean(7, None).await?));
    seen_by.push(format!("cleaned {}", logger.clean(7, Some("audit")).await?));
    seen_by.push(format!(
        "left {}",
        M::read(&logger, Filter::All).await?.len()
    ));
    Ok(seen_by)
}

/// The application's database, `app`, on the database of `deployment`, with nothing of Spatie's.
fn on(deployment: &Deployment) -> ApplicationBuilder {
    let url = deployment.url(60_000);
    base().with_config(move |config, _| {
        config
            .database
            .add_connection("app", ConnectionConfig::new(url.clone()));
    })
}

/// An application with Spatie alone: its provider runs its migration, and its observers log in its
/// `Activity`.
fn with_spatie_alone(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(articles())
        .with_providers(|providers| {
            providers.add(spatie_activitylog::service_provider());
        })
        .with_events(|events, _| spatie_activitylog::observe::<Article>(events))
        .create()
}

/// An application whose logger writes `TenantActivity`, and whose migration is `create_tables`.
fn with_the_crate(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(migrations())
        .with_providers(|providers| {
            providers.add(
                spatie_activitylog::service_provider_with_model::<TenantActivity>()
                    .without_migrations(),
            );
        })
        .with_events(|events, _| observe(events))
        .create()
}

/// An application that ran Spatie's migration, then added the tenant column.
fn with_spatie_s_migrations(deployment: &Deployment) -> Application {
    on(deployment)
        .with_migrations(spatie_migrations())
        .with_providers(|providers| {
            providers.add(spatie_activitylog::service_provider_with_model::<
                TenantActivity,
            >());
        })
        .with_events(|events, _| observe(events))
        .create()
}

laravel::db::migrations!(fn articles = "tests/articles");

/// Runs the script of `M` in the application that `app` builds, with the work in `scope`, on a
/// new database of its own, `name`.
async fn run<M: Reads>(
    name: &'static str,
    app: fn(&Deployment) -> Application,
    scope: Current,
) -> Vec<String> {
    let deployment = Deployment::new(name);
    Box::pin(deployment.run(app(&deployment), async || {
        let seen = Box::pin(redhaven_tenant_contract::enter(scope, script::<M>())).await?;
        if M::TENANTS {
            let tenants: Vec<String> = db::table("activity_log")
                .select(["tenant_id"])
                .get()
                .await?;
            assert!(tenants.iter().all(String::is_empty), "{tenants:?}");
        }
        Ok(seen)
    }))
    .await
}

#[laravel::test]
async fn without_a_tenancy_package_the_crate_does_the_work_of_spatie_alone() {
    let alone = run::<Activity>("parity_alone", with_spatie_alone, Current::Outside).await;
    let outside = run::<TenantActivity>("parity_outside", with_the_crate, Current::Outside).await;
    let in_central =
        run::<TenantActivity>("parity_central", with_the_crate, Current::Central).await;
    let on_spatie_s = run::<TenantActivity>(
        "parity_migrated",
        with_spatie_s_migrations,
        Current::Outside,
    )
    .await;

    assert_eq!(alone.len(), 9, "{alone:#?}");
    assert!(alone[0].contains("published 1"), "{alone:#?}");
    assert!(alone[0].contains("edited 2"), "{alone:#?}");
    assert_eq!(alone[6..], ["cleaned 1", "cleaned 0", "left 5"]);
    assert_eq!(outside, alone);
    assert_eq!(in_central, alone);
    assert_eq!(on_spatie_s, alone);
}
