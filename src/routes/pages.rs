use acton_service::prelude::*;
use axum::response::Redirect;

use crate::session::AuthenticatedClient;

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPageTemplate {
    error: Option<String>,
}

#[derive(Template)]
#[template(path = "inbox.html")]
struct InboxTemplate {
    username: String,
    active_app: String,
    version: &'static str,
}

#[derive(Template)]
#[template(path = "calendar.html")]
struct CalendarTemplate {
    username: String,
    active_app: String,
    version: &'static str,
}

#[derive(Template)]
#[template(path = "contacts.html")]
struct ContactsTemplate {
    username: String,
    active_app: String,
    version: &'static str,
}

pub async fn index(_: AuthenticatedClient) -> Redirect {
    Redirect::to("/inbox")
}

pub async fn login_page() -> impl IntoResponse {
    HtmlTemplate::page(LoginPageTemplate { error: None })
}

pub async fn inbox(AuthenticatedClient(_, username, _): AuthenticatedClient) -> impl IntoResponse {
    HtmlTemplate::page(InboxTemplate {
        username,
        active_app: "mail".to_string(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

pub async fn calendar(
    AuthenticatedClient(_, username, _): AuthenticatedClient,
) -> impl IntoResponse {
    HtmlTemplate::page(CalendarTemplate {
        username,
        active_app: "calendar".to_string(),
        version: env!("CARGO_PKG_VERSION"),
    })
}

pub async fn contacts(
    AuthenticatedClient(_, username, _): AuthenticatedClient,
) -> impl IntoResponse {
    HtmlTemplate::page(ContactsTemplate {
        username,
        active_app: "contacts".to_string(),
        version: env!("CARGO_PKG_VERSION"),
    })
}
