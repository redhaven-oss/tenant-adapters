//! A program with a tenancy package: this test binary submits a `Tenancy`, and enters each scope
//! itself, as a tenancy package does. `redhaven_tenant_contract::tenancy()` is the same in each test of a
//! binary, so the tests of a program without one are in other files.

mod common;

use common::*;
use laravel::db;
use laravel::model::create;
use laravel::time::SignedDuration;
use redhaven_tenant_contract::{Current, Tenancy};
use redhaven_tenant_spatie_activitylog::{Error, TenantActivityQuery};
use spatie_activitylog::{ActivityQuery, ModelRef};

redhaven_tenant_contract::tenancy!(Tenancy::new("tenant-adapters-tests"));

/// Logs the activity `description` on the article `1`, with the work in `scope`.
async fn log_in(scope: Current, description: &str) -> spatie_activitylog::Result<Option<i64>> {
    redhaven_tenant_contract::enter(scope, log(1, description)).await
}

/// The descriptions of the activities that the crate reads, with the work in `scope`.
async fn descriptions_in(scope: Current) -> spatie_activitylog::Result<Vec<String>> {
    redhaven_tenant_contract::enter(scope, descriptions()).await
}

/// The descriptions of the activities that `query` reads, with the work in `scope`.
async fn read_in(
    scope: Current,
    query: TenantActivityQuery,
) -> spatie_activitylog::Result<Vec<String>> {
    let activities = redhaven_tenant_contract::enter(scope, read(query)).await?;
    Ok(activities
        .into_iter()
        .map(|activity| activity.description)
        .collect())
}

/// Deletes the rows of the tenant `id` from each tenant table, as a tenancy package does on
/// `tenants::delete`.
async fn delete_tenant(id: &str) -> laravel::Result<()> {
    for table in redhaven_tenant_contract::tenant_tables() {
        db::table(table.table())
            .filter(db::col(table.column()).eq(id))
            .delete()
            .await?;
    }
    Ok(())
}

fn texts(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn the_tenancy_package_finds_the_activity_log_and_its_tenant_column() {
    let tables: Vec<_> = redhaven_tenant_contract::tenant_tables()
        .map(|table| (table.table(), table.column()))
        .collect();

    assert_eq!(tables, [("activity_log", "tenant_id")]);
}

#[laravel::test(app = common::create)]
async fn two_tenants_each_have_their_own_activities() -> laravel::Result<()> {
    log_in(tenant("acme"), "acme published").await?;
    log_in(tenant("globex"), "globex published").await?;
    log_in(tenant("acme"), "acme edited").await?;

    assert_eq!(
        rows().await?,
        [
            row("acme", "acme edited"),
            row("acme", "acme published"),
            row("globex", "globex published"),
        ]
    );
    assert_eq!(
        descriptions_in(tenant("acme")).await?,
        texts(&["acme published", "acme edited"])
    );
    assert_eq!(
        descriptions_in(tenant("globex")).await?,
        texts(&["globex published"])
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn spatie_s_observers_log_a_model_s_events_in_the_tenant_of_the_work() -> laravel::Result<()>
{
    redhaven_tenant_contract::enter(tenant("acme"), async {
        let article = create!(Article { title: "Acme" }).await?;
        article.delete().await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;
    redhaven_tenant_contract::enter(tenant("globex"), async {
        create!(Article { title: "Globex" }).await
    })
    .await?;

    assert_eq!(
        rows().await?,
        [
            row("acme", "created"),
            row("acme", "deleted"),
            row("globex", "created")
        ]
    );
    let acme =
        redhaven_tenant_contract::enter(tenant("acme"), read(TenantActivityQuery::default()))
            .await?;
    assert_eq!(acme[0].attribute_changes["attributes"]["title"], "Acme");
    assert_eq!(acme[0].subject_type.as_deref(), Some("article"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn each_filter_of_the_query_reads_the_activities_of_the_tenant_alone() -> laravel::Result<()>
{
    for id in ["acme", "globex"] {
        redhaven_tenant_contract::enter(tenant(id), async {
            let logger = logger().await?;
            for (log_name, subject, event) in [
                ("audit", 1, "published"),
                ("audit", 2, "edited"),
                ("default", 1, "edited"),
            ] {
                logger
                    .activity()
                    .in_log(log_name)
                    .performed_on(article(subject))
                    .caused_by(article(9))
                    .event(event)
                    .log(format!("{id} {log_name} {subject} {event}"))
                    .await?;
            }
            Ok::<_, spatie_activitylog::Error>(())
        })
        .await?;
    }
    let query = TenantActivityQuery::default;

    for id in ["acme", "globex"] {
        let read = async |query| read_in(tenant(id), query).await;
        let of = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| format!("{id} {name}")).collect()
        };
        assert_eq!(
            read(query().in_log(["audit"])).await?,
            of(&["audit 1 published", "audit 2 edited"])
        );
        assert_eq!(read(query().in_log(Vec::<String>::new())).await?, of(&[]));
        assert_eq!(
            read(query().for_subject(article(1))).await?,
            of(&["audit 1 published", "default 1 edited"])
        );
        assert_eq!(
            read(query().for_event("edited")).await?,
            of(&["audit 2 edited", "default 1 edited"])
        );
        assert_eq!(read(query().caused_by(article(9))).await?.len(), 3);
        assert_eq!(read(query().caused_by(article(1))).await?, of(&[]));
        assert_eq!(
            read(query().offset(1).limit(1)).await?,
            of(&["audit 2 edited"])
        );
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_filters_of_a_model_read_the_activities_of_that_model() -> laravel::Result<()> {
    let query = TenantActivityQuery::default;
    let read = async |query| -> laravel::Result<Vec<String>> {
        let activities = read(query).await?;
        Ok(activities
            .into_iter()
            .map(|activity| activity.description)
            .collect())
    };

    redhaven_tenant_contract::enter(tenant("acme"), async {
        let first = create!(Article { title: "First" }).await?;
        let second = create!(Article { title: "Second" }).await?;
        logger()
            .await?
            .activity()
            .performed_on(ModelRef::of(&first))
            .caused_by(ModelRef::of(&second))
            .log("first, by second")
            .await?;

        assert_eq!(
            read(query().for_model(&first)).await?,
            ["created", "first, by second"]
        );
        assert_eq!(read(query().for_model(&second)).await?, ["created"]);
        assert_eq!(
            read(query().caused_by_model(&second)).await?,
            ["first, by second"]
        );
        assert_eq!(
            read(query().caused_by_model(&first)).await?,
            Vec::<String>::new()
        );
        Ok(())
    })
    .await
}

#[laravel::test(app = common::create)]
async fn spatie_s_own_query_reads_the_activities_of_each_tenant_in_one_database()
-> laravel::Result<()> {
    log_in(tenant("acme"), "acme published").await?;
    log_in(tenant("globex"), "globex published").await?;

    let seen = redhaven_tenant_contract::enter(tenant("acme"), async {
        logger().await?.query(&ActivityQuery::default()).await
    })
    .await?;

    assert_eq!(
        seen.into_iter()
            .map(|activity| activity.tenant_id)
            .collect::<Vec<_>>(),
        ["acme", "globex"],
        "Spatie's `ModelActivityLog::query` has a hook now: hold it to the tenant, then make this \
         test assert that each tenant reads its own activities, and remove AL-2 of ROADMAP.md"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_clean_deletes_the_old_activities_of_the_tenant_alone() -> laravel::Result<()> {
    let long_ago = laravel::now()
        .checked_sub(SignedDuration::from_hours(24 * 30))
        .unwrap()
        .timestamp();
    for scope in [tenant("acme"), tenant("globex"), Current::Central] {
        redhaven_tenant_contract::enter(scope, async {
            let logger = logger().await?;
            for (description, time) in [("old", long_ago), ("new", laravel::now().timestamp())] {
                logger.activity().created_at(time).log(description).await?;
            }
            Ok::<_, spatie_activitylog::Error>(())
        })
        .await?;
    }

    let cleaned = redhaven_tenant_contract::enter(tenant("acme"), async {
        logger().await?.clean(7, None).await
    })
    .await?;
    let in_central = redhaven_tenant_contract::enter(Current::Central, async {
        logger().await?.clean(7, None).await
    })
    .await?;

    assert_eq!((cleaned, in_central), (1, 1));
    assert_eq!(
        rows().await?,
        [
            row("", "new"),
            row("acme", "new"),
            row("globex", "new"),
            row("globex", "old")
        ]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn central_has_the_activities_of_no_tenant() -> laravel::Result<()> {
    log_in(Current::Central, "platform").await?;
    log_in(tenant("acme"), "acme").await?;

    assert_eq!(rows().await?, [row("", "platform"), row("acme", "acme")]);
    assert_eq!(
        descriptions_in(Current::Central).await?,
        texts(&["platform"])
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn with_a_tenancy_package_work_outside_every_scope_is_refused() -> laravel::Result<()> {
    let logged = log(1, "outside").await.unwrap_err();
    let read = descriptions().await.unwrap_err();
    let cleaned = logger().await?.clean(7, None).await.unwrap_err();
    let created = create!(Article { title: "Outside" }).await.unwrap_err();

    for error in [&logged, &read, &cleaned] {
        assert!(is_outside(error), "{error}");
    }
    assert!(is_outside(&created), "{created}");
    assert_eq!(count("activity_log").await?, 0);
    assert_eq!(
        count("articles").await?,
        1,
        "outside a transaction, the framework commits the article before Spatie's observer fails"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn in_a_transaction_a_model_s_write_that_its_activity_refuses_rolls_back()
-> laravel::Result<()> {
    let created = db::default_connection()?
        .transaction(async |_| create!(Article { title: "Outside" }).await)
        .await
        .unwrap_err();

    assert!(is_outside(&created), "{created}");
    assert_eq!(count("activity_log").await?, 0);
    assert_eq!(count("articles").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_tenant_s_id_has_1_to_63_characters() -> laravel::Result<()> {
    let longest = "a".repeat(63);
    log_in(tenant(&longest), "longest").await?;

    for (id, length) in [(String::new(), 0), ("a".repeat(64), 64)] {
        let error = log_in(tenant(&id), "invalid").await.unwrap_err();
        assert!(
            matches!(adapter(&error), Error::InvalidTenant { length: found } if *found == length),
            "{error}"
        );
        let error = descriptions_in(tenant(&id)).await.unwrap_err();
        assert!(matches!(adapter(&error), Error::InvalidTenant { .. }));
    }
    assert_eq!(rows().await?, [row(&longest, "longest")]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_activity_never_names_its_own_tenant() -> laravel::Result<()> {
    let error = redhaven_tenant_contract::enter(tenant("acme"), async {
        logger()
            .await?
            .activity()
            .tap(|draft| {
                draft.extra.insert("tenant_id".into(), "globex".into());
                Ok(())
            })?
            .log("across")
            .await
    })
    .await
    .unwrap_err();

    assert!(
        matches!(&error, spatie_activitylog::Error::ReservedColumn(column) if column == "tenant_id"),
        "{error}"
    );
    assert_eq!(count("activity_log").await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn deleting_a_tenant_s_rows_removes_its_activities_and_keeps_the_others()
-> laravel::Result<()> {
    log_in(Current::Central, "central").await?;
    log_in(tenant("acme"), "acme").await?;
    log_in(tenant("globex"), "globex").await?;

    delete_tenant("acme").await?;

    assert_eq!(rows().await?, [row("", "central"), row("globex", "globex")]);
    assert_eq!(descriptions_in(tenant("acme")).await?, texts(&[]));
    assert_eq!(descriptions_in(tenant("globex")).await?, texts(&["globex"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn two_tenants_whose_ids_differ_in_case_have_their_own_activities() -> laravel::Result<()> {
    log_in(tenant("acme"), "lower").await?;
    log_in(tenant("Acme"), "upper").await?;

    assert_eq!(descriptions_in(tenant("acme")).await?, texts(&["lower"]));
    assert_eq!(descriptions_in(tenant("Acme")).await?, texts(&["upper"]));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_buffered_logger_writes_in_the_tenant_of_its_flush() -> laravel::Result<()> {
    let mut config = spatie_activitylog::Config::default();
    config.buffer.enabled = true;
    let logger = spatie_activitylog::ModelActivityLog::<
        redhaven_tenant_spatie_activitylog::TenantActivity,
    >::for_model(config);
    redhaven_tenant_contract::enter(tenant("acme"), async {
        logger.activity().log("buffered in acme").await
    })
    .await?;

    let flushed = redhaven_tenant_contract::enter(tenant("globex"), logger.flush()).await?;

    assert_eq!(flushed, 1);
    assert_eq!(
        rows().await?,
        [row("globex", "buffered in acme")],
        "a buffer keeps the tenant of each log now: make this test assert that the activity is \
         acme's, and remove the limit of the README"
    );
    Ok(())
}
