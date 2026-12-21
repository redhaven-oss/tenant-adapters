//! Tests of what only a deployment shows: writers on connections of their own, whose transactions
//! commit. An application in a test has one connection and never commits. So each test here has an
//! application in the `production` environment, on a database of its own.

mod common;

use common::deployment::{Deployment, together};
use common::{add, exists, media_library, names, row, rows, tenant};
use redhaven_tenant_contract::Current;

/// Adds the file `name` to the article `1` in `scope`, on a connection of the pool.
async fn add_in(scope: Current, name: String) -> spatie_medialibrary::Result<String> {
    redhaven_tenant_contract::enter(scope, async move {
        let media = add(1, &name).await?;
        Ok(media.original_path)
    })
    .await
}

#[laravel::test]
async fn many_writers_in_one_tenant_each_add_a_file_to_the_tenant_s_directory() {
    let deployment = Deployment::new("one_tenant");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let work = (0..8).map(|n| add_in(tenant("acme"), format!("{n}.txt")));
        let done = Box::pin(together(work)).await;

        let mut paths = Vec::new();
        for path in done {
            paths.push(path?);
        }
        for path in &paths {
            assert!(path.starts_with("tenants/acme/"), "{path}");
            assert!(exists(path).await?, "{path}");
        }
        let expected: Vec<_> = (0..8).map(|n| row("acme", &format!("{n}.txt"))).collect();
        assert_eq!(rows().await?, expected);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn writers_in_many_tenants_each_add_a_file_of_their_own() {
    let deployment = Deployment::new("many_tenants");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let work = ids.map(|id| add_in(tenant(id), format!("{id}.txt")));
        let work = work
            .into_iter()
            .chain([add_in(Current::Central, "central.txt".to_owned())]);
        let done = Box::pin(together(work)).await;

        for done in done {
            done?;
        }
        let mut expected = vec![row("", "central.txt")];
        expected.extend(ids.map(|id| row(id, &format!("{id}.txt"))));
        assert_eq!(rows().await?, expected);
        for id in ids {
            let seen = redhaven_tenant_contract::enter(tenant(id), names(1)).await?;
            assert_eq!(seen, [format!("{id}.txt")]);
        }
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn a_committed_media_item_of_a_tenant_is_never_seen_on_the_connections_of_another() {
    let deployment = Deployment::new("committed");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let id = redhaven_tenant_contract::enter(tenant("acme"), add(1, "acme.txt"))
            .await?
            .id;

        let work = ["acme", "globex", "acme", "globex"].map(|scope| {
            redhaven_tenant_contract::enter(tenant(scope), async move {
                let library = media_library().await?;
                Ok::<_, spatie_medialibrary::Error>((
                    names(1).await?,
                    library.find(id).await.is_ok(),
                ))
            })
        });
        let seen: Vec<_> = Box::pin(together(work))
            .await
            .into_iter()
            .collect::<Result<_, _>>()?;

        let acme = (vec!["acme.txt".to_owned()], true);
        let globex = (Vec::new(), false);
        assert_eq!(seen, [acme.clone(), globex.clone(), acme, globex]);
        Ok(())
    }))
    .await;
}

#[laravel::test]
async fn two_saves_of_one_revision_of_a_tenant_s_media_item_save_once() {
    let deployment = Deployment::new("saves");
    Box::pin(deployment.run(deployment.configure().create(), async || {
        let media = redhaven_tenant_contract::enter(tenant("acme"), add(1, "acme.txt")).await?;

        let work = ["first", "second", "third", "fourth"].map(|name| {
            let mut media = media.clone();
            redhaven_tenant_contract::enter(tenant("acme"), async move {
                media.name = name.to_owned();
                media_library().await?.save(&mut media).await
            })
        });
        let done = Box::pin(together(work)).await;

        assert_eq!(done.iter().filter(|done| done.is_ok()).count(), 1);
        for error in done.iter().filter_map(|done| done.as_ref().err()) {
            assert!(
                matches!(error, spatie_medialibrary::Error::Conflict(id) if *id == media.id),
                "{error}"
            );
        }
        let saved = redhaven_tenant_contract::enter(tenant("acme"), async {
            media_library().await?.find(media.id).await
        })
        .await?;
        assert_eq!(saved.revision, 1);
        Ok(())
    }))
    .await;
}
