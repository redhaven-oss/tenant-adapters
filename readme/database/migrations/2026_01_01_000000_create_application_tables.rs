pub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    for name in ["articles", "posts"] {
        tx.schema()
            .create(name, |table| {
                table.id();
                table.string("title");
            })
            .await?;
    }
    tx.schema()
        .create("users", |table| {
            table.id();
            table.string("email");
            table.string("password");
            table.remember_token();
        })
        .await
}
