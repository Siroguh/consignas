use crate::models::User;
use laravel::{
    console::{Console, command},
    db,
    model::{create, update},
    prelude::*,
};
use std::path::PathBuf;

/// Create a password-protected UI operator. The password file is read without printing its contents.
#[command("users:create")]
async fn store(
    email: String,
    name: String,
    #[arg(long)] password_file: PathBuf,
    #[arg(long)] read_only: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let email = email.trim().to_lowercase();
    let password = tokio::fs::read_to_string(password_file).await?;
    let password = password.trim_end();
    if password.len() < 12 || !email.contains('@') || name.trim().is_empty() {
        return Err(laravel::abort(422));
    }
    let user = db::transaction(async |_| {
        let mut user = create!(User {
            name: &name,
            email: &email,
            password,
            can_write_catalogue: !read_only,
            can_write_plans: !read_only,
            can_write_production: !read_only
        })
        .await?;
        let id = i64::try_from(user.id).map_err(|_| laravel::abort(500))?;
        let actor = db::query!("INSERT INTO actors(kind,user_id,label) VALUES ('person',{id},{name}) RETURNING id")
            .insert_returning_id()
            .await?
            .or_abort(500)?;
        update!(user { actor_id: Some(actor) }).await?;
        Ok(user)
    })
    .await?;
    console.success(format!("Usuario creado: {}", user.email));
    Ok(())
}
