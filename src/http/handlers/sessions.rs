use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::models::User;

#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("Login", ())
}

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
}

pub async fn store(auth: Auth<User>, input: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let limit = Limit::per_minute(5);
    let key = format!("login:{}|{}", input.email, input.request().ip());
    rate_limit::check(&key, limit).await??;
    if let Err(error) = auth.attempt(&input.email, &input.password).await {
        rate_limit::hit(&key, limit).await?;
        return Err(error);
    }
    rate_limit::clear(&key).await?;
    Ok(Redirect::intended(super::workspace::index, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();
    Ok(Redirect::to("/login"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, min_length(12), confirmed)]
    password: Password,
}

pub async fn update(auth: Auth<User>, Valid(input): Valid<ChangePassword>) -> laravel::Result<Redirect> {
    let _ = &input.current_password;
    auth.update_password(&input.password).await?;
    inertia::flash("notice", "Contraseña actualizada.")?;
    Ok(Redirect::to("/account"))
}
