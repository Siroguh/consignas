use laravel::console::{Console, command};

use crate::actions::api_tokens;

/// Authorize an individual operator for browser sign-in without issuing a plaintext API key.
#[command("api:terminal")]
async fn terminal(
    actor: i64,
    email: String,
    #[arg(long)] write: bool,
    #[arg(long)] plans: bool,
    #[arg(long)] production: bool,
    #[arg(long, default_value_t = 30)] days: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    let id = api_tokens::grant_terminal(actor, &email, write, plans, production, days).await?;
    console.line(format!("Token ID: {id}"));
    Ok(())
}

/// Issue an API credential; the plaintext token is displayed only once.
#[command("api:token")]
async fn issue(
    actor: i64,
    name: String,
    /// Allow publishing sensor mapping revisions as well as reading the catalogue.
    #[arg(long)]
    write: bool,
    /// Allow creating plans and publishing their versions.
    #[arg(long)]
    plans: bool,
    /// Allow lot movements and manual setpoints.
    #[arg(long)]
    production: bool,
    #[arg(long, default_value_t = 30)] days: u32,
    console: &mut Console,
) -> laravel::Result<()> {
    let (id, token) = api_tokens::issue(actor, &name, write, plans, production, days).await?;
    console.line(format!("Token ID: {id}"));
    console.line(token);
    Ok(())
}

/// Revoke an API credential immediately.
#[command("api:revoke-token")]
async fn revoke(id: i64, console: &mut Console) -> laravel::Result<()> {
    api_tokens::revoke(id).await?;
    console.success("Token revoked.");
    Ok(())
}
