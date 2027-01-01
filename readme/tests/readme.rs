//! The Rust examples of the adapters' READMEs, each in a test or in code that a test boots. A module
//! for each adapter holds its examples. The context around an example, such as a model or a route, is
//! what an application would have.

use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::database::ConnectionConfig;
use laravel::config::filesystems::LocalDisk;
use laravel::foundation::ApplicationBuilder;
use laravel::hash::PasswordHash;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use redhaven_tenantry::{TenantId, TenantryServiceProvider, by, run, tenants};

laravel::db::migrations!(fn migrations = "database/migrations");

/// An application with Tenantry and each adapter, as its README sets it up, on an empty SQLite
/// database. A queued job runs at once.
fn create() -> Application {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("QUEUE_CONNECTION", "sync")
        .with_env("CENTRAL_DOMAINS", "app.test")
        .with_migrations(migrations())
        .with_config(|config, _| {
            let mut memory = ConnectionConfig::new("sqlite::memory:");
            memory.max_connections = 1;
            config.database.default = "app".into();
            config.database.add_connection("app", memory);
            let disk = concat!(env!("CARGO_TARGET_TMPDIR"), "/disk");
            config
                .filesystems
                .add_disk("public", LocalDisk::new(disk).public());
        })
        .with_providers(|providers| {
            providers.add(TenantryServiceProvider::new().identify(by::domain()));
        });
    let app = activitylog::set_up(app);
    let app = medialibrary::set_up(app);
    let app = permission::set_up(app);
    let app = tags::set_up(app);
    let app = webhook_client::set_up(app);

    app.refresh_database().create()
}

/// Creates the tenants `acme`, whose domain is `acme.test`, and `globex`.
async fn create_tenants() -> laravel::Result<(TenantId, TenantId)> {
    let (acme, globex): (TenantId, TenantId) = ("acme".parse()?, "globex".parse()?);
    tenants::create()
        .id(acme.clone())
        .domain("acme.test")
        .await?;
    tenants::create().id(globex.clone()).await?;
    Ok((acme, globex))
}

mod activitylog {
    use super::*;
    use laravel::container::Inject;
    use laravel::queue::{IntoMiddleware, Queueable, job};
    use redhaven_tenant_spatie_activitylog::TenantActivityQuery;
    use redhaven_tenantry::in_tenant;
    use spatie_activitylog::{ActivityModel, LogOptions, ModelActivityLog, ModelRef};

    use redhaven_tenant_spatie_activitylog::TenantActivity;

    #[model(morph = "article")]
    pub struct Article {
        pub id: i64,
        pub title: String,
    }

    impl ActivityModel for Article {
        fn get_activitylog_options(&self) -> LogOptions {
            LogOptions::defaults().log_only(["title"])
        }
    }

    pub fn set_up(app: ApplicationBuilder) -> ApplicationBuilder {
        let app = app.with_providers(|providers| {
            providers.add(
                spatie_activitylog::service_provider_with_model::<TenantActivity>()
                    .without_migrations(),
            );
        });

        app.with_events(|events, _| {
            spatie_activitylog::observe_with_model::<Article, TenantActivity>(events);
        })
    }

    #[derive(Queueable)]
    struct Publish {
        article_id: i64,
        tenant_id: Option<TenantId>,
    }

    #[job]
    impl Publish {
        fn middleware(&self) -> impl IntoMiddleware {
            self.tenant_id.clone().map(in_tenant)
        }

        async fn handle(
            self,
            logger: Inject<ModelActivityLog<TenantActivity>>,
        ) -> laravel::Result<()> {
            let article = ModelRef::new("article", self.article_id);
            logger
                .activity()
                .performed_on(article)
                .log("published")
                .await?;
            Ok(())
        }
    }

    /// Logs on a new article, and returns what the tenant reads of it.
    async fn log_and_read() -> laravel::Result<Vec<String>> {
        let article = create!(Article { title: "Tenants" }).await?;

        let logger = laravel::resolve::<ModelActivityLog<TenantActivity>>().await?;
        logger
            .activity()
            .performed_on(ModelRef::of(&article))
            .log("published")
            .await?;

        let activities = TenantActivityQuery::default()
            .for_model(&article)
            .get(&logger)
            .await?;

        Ok(activities.into_iter().map(|it| it.description).collect())
    }

    /// How many activities the tenant of the work has.
    async fn count() -> laravel::Result<usize> {
        let logger = laravel::resolve::<ModelActivityLog<TenantActivity>>().await?;
        Ok(TenantActivityQuery::default().get(&logger).await?.len())
    }

    #[laravel::test(app = create)]
    async fn a_tenant_logs_and_reads_its_own_activities() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;

        let read = run(&acme, log_and_read).await?;

        assert_eq!(read, ["created", "published"]);
        assert_eq!(run(&globex, count).await?, 0);
        Ok(())
    }

    #[laravel::test(app = create)]
    async fn a_job_logs_in_the_tenant_that_it_carries() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;

        let tenant_id = Some(acme.clone());
        let article_id = 1;
        Publish {
            article_id,
            tenant_id,
        }
        .dispatch()
        .await?;

        assert_eq!(run(&acme, count).await?, 1);
        assert_eq!(run(&globex, count).await?, 0);
        Ok(())
    }
}

mod medialibrary {
    use super::*;
    use laravel::container::Inject;
    use laravel::queue::{IntoMiddleware, Queueable, job};
    use spatie_medialibrary::{Conversion, MediaLibrary, ModelRef};

    use redhaven_tenantry::{TenantId, in_tenant};

    pub fn set_up(app: ApplicationBuilder) -> ApplicationBuilder {
        app.with_providers(|providers| {
            providers.add(spatie_medialibrary::service_provider().without_migrations());
        })
        .with_services(|services| {
            let mut library = spatie_medialibrary::MediaLibrary::from_config(services.config());
            redhaven_tenant_spatie_medialibrary::tenant_library(&mut library);

            library.conversion_job(|media_id, conversion| Convert {
                media_id,
                conversion,
                tenant_id: redhaven_tenantry::id().ok(),
            });

            library.register_conversion("photo", Conversion::new("thumb").width(1).non_optimized());

            services.instance(library);
        })
    }

    #[derive(Queueable)]
    struct Convert {
        media_id: i64,
        conversion: Conversion,
        tenant_id: Option<TenantId>,
    }

    #[job]
    impl Convert {
        fn middleware(&self) -> impl IntoMiddleware {
            self.tenant_id.clone().map(in_tenant)
        }

        async fn handle(self, library: Inject<MediaLibrary>) -> laravel::Result<()> {
            library
                .perform_conversion(self.media_id, &self.conversion)
                .await?;
            Ok(())
        }
    }

    /// A PNG of two pixels.
    fn png() -> laravel::Result<Vec<u8>> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(2, 1).write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(bytes.into_inner())
    }

    #[laravel::test(app = create)]
    async fn the_job_converts_the_media_of_its_tenant() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;
        let photo = ModelRef::new("photo", 1_i64);
        let library = laravel::resolve::<MediaLibrary>().await?;

        let added = run(&acme, async || {
            let added = library
                .add_media_from_bytes(&photo, "photo.png", png()?)
                .to_media_collection("photos", None)
                .await?;
            Ok::<_, laravel::Error>(library.find(added.id).await?)
        })
        .await?;

        let thumb = &added.generated_conversions["thumb"];
        assert!(thumb.starts_with("tenants/acme/"), "{thumb}");
        let others = run(&globex, async || {
            Ok::<_, laravel::Error>(library.get_media(&photo, "photos").await?)
        })
        .await?;
        assert_eq!(others.len(), 0);
        Ok(())
    }
}

mod permission {
    use super::*;
    use redhaven_tenant_spatie_permission::{TenantRegistrar, TenantRole};
    use spatie_permission::PermissionModel;

    use redhaven_tenant_spatie_permission::HasTenantRoles;

    #[model(morph = "user")]
    #[derive(Authenticatable)]
    pub struct User {
        pub id: i64,
        pub email: String,
        #[serde(skip)]
        pub password: PasswordHash,
        #[serde(skip)]
        pub remember_token: Option<RememberToken>,
    }

    pub fn set_up(app: ApplicationBuilder) -> ApplicationBuilder {
        app.with_providers(|providers| {
            providers.add(spatie_permission::service_provider::<User, TenantRole>());
        })
    }

    /// Creates the role `editor` with its permission, and gives it to `user`.
    async fn make_an_editor(user: &User) -> laravel::Result<bool> {
        let registrar = laravel::resolve::<TenantRegistrar>().await?;
        let edit = registrar
            .find_or_create_permission("edit articles", "web")
            .await?;
        let editor = registrar.find_or_create_role("editor", "web", None).await?;
        registrar
            .role(&editor)
            .await?
            .give_permission_to(edit.identifier())
            .await?;

        user.assign_role("editor").await?;
        let allowed = user.check_permission_to("edit articles").await?;

        Ok(allowed)
    }

    #[laravel::test(app = create)]
    async fn a_user_has_a_role_in_one_tenant_alone() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;
        let user = create!(User {
            email: "ada@example.test",
            password: "password"
        })
        .await?;

        assert!(run(&acme, || make_an_editor(&user)).await?);
        assert!(!run(&globex, || user.has_role("editor")).await?);
        Ok(())
    }
}

mod tags {
    use super::*;
    use laravel::queue::{IntoMiddleware, Queueable, job};
    use redhaven_tenantry::in_tenant;

    use redhaven_tenant_spatie_tags::{HasTenantTags, TenantTag, TenantTagQuery};

    #[model(morph = "post")]
    pub struct Post {
        pub id: i64,
        pub title: String,
    }

    impl spatie_tags::HasTags for Post {
        type Tag = TenantTag;
    }

    pub fn set_up(app: ApplicationBuilder) -> ApplicationBuilder {
        let app = app.with_providers(|providers| {
            providers.add(spatie_tags::service_provider());
        });

        app.with_events(|events, _| {
            spatie_tags::listen::<Post>(events);
        })
    }

    #[derive(Queueable)]
    struct TagPost {
        post_id: i64,
        tenant_id: Option<TenantId>,
    }

    #[job]
    impl TagPost {
        fn middleware(&self) -> impl IntoMiddleware {
            self.tenant_id.clone().map(in_tenant)
        }

        async fn handle(self) -> laravel::Result<()> {
            let tags = spatie_tags::Tags::for_model::<TenantTag>("en")?;
            let post = Post::find_or_fail(self.post_id).await?;
            post.tenant_taggable()
                .attach_names(&tags, &["rust"], None)
                .await?;
            Ok(())
        }
    }

    /// Tags `post`, and returns the titles of the posts with the tag.
    async fn tag_and_find(post: &Post) -> laravel::Result<Vec<String>> {
        let tags = spatie_tags::Tags::for_model::<TenantTag>("en")?;
        post.tenant_taggable()
            .attach_names(&tags, &["rust"], None)
            .await?;
        let posts = Post::query()
            .with_any_tag_names(&tags, &["rust"], None)
            .get()
            .await?;

        Ok(posts.into_iter().map(|post| post.title).collect())
    }

    /// How many tags the tenant of the work has.
    async fn count() -> laravel::Result<usize> {
        Ok(spatie_tags::Tags::<TenantTag>::ordered().get().await?.len())
    }

    #[laravel::test(app = create)]
    async fn a_tenant_finds_the_posts_of_its_own_tags() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;
        let post = create!(Post { title: "Tenants" }).await?;

        let found = run(&acme, || tag_and_find(&post)).await?;

        assert_eq!(found, ["Tenants"]);
        assert_eq!(run(&globex, count).await?, 0);
        Ok(())
    }

    #[laravel::test(app = create)]
    async fn a_job_tags_in_the_tenant_that_it_carries() -> laravel::Result<()> {
        let (acme, globex) = create_tenants().await?;
        let post_id = create!(Post { title: "Tenants" }).await?.id;

        let tenant_id = Some(acme.clone());
        TagPost { post_id, tenant_id }.dispatch().await?;

        assert_eq!(run(&acme, count).await?, 1);
        assert_eq!(run(&globex, count).await?, 0);
        Ok(())
    }
}

mod webhook_client {
    use super::*;
    use std::future::{Ready, ready};
    use std::sync::{Arc, Mutex};

    use laravel::http::{Request, Response};
    use laravel::queue::{IntoMiddleware, Queueable, job};
    use serde_json::{Value, json};
    use spatie_laravel_webhook_client::{SignatureValidator, WebhookConfig};

    use redhaven_tenant_spatie_webhook_client::{TenantWebhookCall, TenantWebhookCallModel};
    use redhaven_tenantry::{TenantId, in_tenant};
    use spatie_laravel_webhook_client::{Error, QueuedJob, WebhookProcessor};

    pub fn set_up(app: ApplicationBuilder) -> ApplicationBuilder {
        app.with_providers(|providers| {
            providers.add(spatie_laravel_webhook_client::service_provider().without_migrations());
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.post("/webhooks", receive);
            });
        })
    }

    /// The payments that `ProcessPayment` recorded, each with its tenant.
    static PAYMENTS: Mutex<Vec<(Option<TenantId>, Value)>> = Mutex::new(Vec::new());

    fn record_payment(payload: &Value) -> Ready<laravel::Result<()>> {
        let tenant = redhaven_tenantry::id().ok();
        PAYMENTS.lock().unwrap().push((tenant, payload.clone()));
        ready(Ok(()))
    }

    /// A validator that accepts each request, in the place of one that checks a signature.
    struct Trust;

    impl SignatureValidator for Trust {
        fn is_valid(&self, _: &Request, _: &WebhookConfig) -> Result<bool, Error> {
            Ok(true)
        }
    }

    fn config() -> WebhookConfig {
        let mut config = WebhookConfig::new("stripe", "secret");
        config.signature_validator = Arc::new(Trust);
        config
    }

    #[derive(Queueable)]
    pub struct ProcessPayment {
        pub call_id: i64,
        pub tenant_id: Option<TenantId>,
    }

    #[job]
    impl ProcessPayment {
        fn middleware(&self) -> impl IntoMiddleware {
            self.tenant_id.clone().map(in_tenant)
        }

        async fn handle(self) -> laravel::Result<()> {
            if let Some(call) = TenantWebhookCall::find(self.call_id).await? {
                record_payment(&call.call.payload).await?;
            }
            Ok(())
        }
    }

    pub async fn receive(request: Request) -> Result<Response, Error> {
        let job = QueuedJob::new(|call: TenantWebhookCall| ProcessPayment {
            call_id: call.call.id,
            tenant_id: call.tenant_id.parse().ok(),
        });
        WebhookProcessor::new(config(), TenantWebhookCallModel, job)
            .process(request)
            .await
    }

    #[laravel::test(app = create)]
    async fn the_job_processes_the_call_in_the_tenant_of_the_request(
        app: Application,
    ) -> laravel::Result<()> {
        let (acme, _) = create_tenants().await?;
        let payment = json!({ "amount": 5 });

        app.post("http://acme.test/api/webhooks")
            .json(&payment)
            .await
            .assert_ok();

        assert_eq!(*PAYMENTS.lock().unwrap(), [(Some(acme), payment)]);
        Ok(())
    }
}
