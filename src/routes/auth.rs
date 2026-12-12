use acton_service::prelude::*;
use axum::Extension;
use axum::response::Redirect;
use secrecy::{ExposeSecret, SecretString};

use crate::config::MissiveConfig;
use crate::error::MissiveError;
use crate::jmap::create_client;
use crate::session::JmapClientCache;

#[derive(Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: SecretString,
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginTemplate {
    error: Option<String>,
}

pub async fn login(
    State(state): State<AppState<MissiveConfig>>,
    Extension(cache): Extension<JmapClientCache>,
    Extension(session): Extension<Session>,
    Form(form): Form<LoginForm>,
) -> std::result::Result<Response, MissiveError> {
    let jmap_url = &state.config().custom.jmap_url;
    info!(
        "Login attempt: user={}, jmap_url={}",
        form.username, jmap_url
    );
    match create_client(jmap_url, &form.username, form.password.expose_secret()).await {
        Ok(client) => {
            cache.login(&session, form.username, client).await?;
            Ok(Redirect::to("/inbox").into_response())
        }
        Err(_) => Ok(HtmlTemplate::page(LoginTemplate {
            error: Some("Invalid credentials".to_string()),
        })
        .into_response()),
    }
}

pub async fn logout(
    Extension(cache): Extension<JmapClientCache>,
    Extension(session): Extension<Session>,
) -> std::result::Result<Redirect, MissiveError> {
    cache.logout(&session).await?;
    Ok(Redirect::to("/login"))
}
