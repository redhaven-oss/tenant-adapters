pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    redhaven_tenant_spatie_activitylog::create_tables(tx).await?;
    tx.schema()
        .create("posts", |table| {
            table.id();
            table.string("title");
        })
        .await
}
