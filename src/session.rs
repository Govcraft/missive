use std::sync::Arc;

use acton_service::prelude::{AppState, tokio};
use acton_service::session::Session;
use axum::extract::FromRequestParts;
use dashmap::DashMap;
use jmap_client::client::Client;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};
use tower_sessions_core::session::Id;

use crate::config::MissiveConfig;
use crate::error::MissiveError;

const AUTHENTICATED: &str = "missive.authenticated";

/// JMAP clients hold an authorization header. Only the opaque session ID and
/// a marker belong in the store. Never rebuild a client from another login.
#[derive(Clone, Default)]
pub struct JmapClientCache(Arc<DashMap<Id, Login>>);

struct Login {
    username: String,
    client: Arc<Client>,
    expires: Instant,
    revoked: watch::Sender<()>,
}

#[derive(Clone)]
pub struct SessionLifetime(watch::Receiver<()>);

impl SessionLifetime {
    pub async fn ended(mut self) {
        // Removing the login drops its only sender, ending all listeners.
        let _ = self.0.changed().await;
    }
}

impl JmapClientCache {
    pub async fn login(
        &self,
        session: &Session,
        username: String,
        client: Client,
    ) -> Result<(), MissiveError> {
        if let Some(id) = session.id() {
            self.0.remove(&id);
            session.clear().await;
            // Clearing data alone leaves the old ID on the underlying record.
            session.cycle_id().await.map_err(store_error)?;
        }
        session
            .insert(AUTHENTICATED, true)
            .await
            .map_err(store_error)?;
        // Bound credential retention even when flash messages refresh the cookie.
        let expires = Instant::now() + session.expiry_age().unsigned_abs();
        session.save().await.map_err(store_error)?;
        let id = session.id().ok_or(MissiveError::SessionUnavailable)?;
        let (revoked, mut cancellation) = watch::channel(());
        self.0.insert(
            id,
            Login {
                username,
                client: Arc::new(client),
                expires,
                revoked,
            },
        );

        // Expire idle logins even if the browser never returns. Logout cancels
        // this timer without keeping a reference to the client or cache alive.
        let cache = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            tokio::select! {
                _ = sleep_until(expires) => {
                    if let Some(cache) = cache.upgrade() {
                        cache.remove_if(&id, |_, login| login.expires <= Instant::now());
                    }
                }
                _ = cancellation.changed() => {}
            }
        });
        Ok(())
    }

    pub async fn logout(&self, session: &Session) -> Result<(), MissiveError> {
        // Revoke access even if the backend cannot delete its record.
        if let Some(id) = session.id() {
            self.0.remove(&id);
        }
        session.flush().await.map_err(store_error)
    }

    async fn authenticate(
        &self,
        session: Session,
    ) -> Result<(AuthenticatedClient, SessionLifetime), MissiveError> {
        let id = session.id().ok_or(MissiveError::SessionRequired)?;
        if session
            .get::<bool>(AUTHENTICATED)
            .await
            .map_err(store_error)?
            != Some(true)
        {
            self.0.remove(&id);
            return Err(MissiveError::SessionRequired);
        }
        let login = self
            .0
            .get(&id)
            .filter(|login| login.expires > Instant::now())
            .ok_or(MissiveError::SessionRequired)?;
        Ok((
            AuthenticatedClient(Arc::clone(&login.client), login.username.clone(), session),
            SessionLifetime(login.revoked.subscribe()),
        ))
    }
}

fn store_error(_: tower_sessions_core::session::Error) -> MissiveError {
    MissiveError::SessionUnavailable
}

pub struct AuthenticatedClient(pub Arc<Client>, pub String, pub Session);

impl FromRequestParts<AppState<MissiveConfig>> for AuthenticatedClient {
    type Rejection = MissiveError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &AppState<MissiveConfig>,
    ) -> Result<Self, Self::Rejection> {
        let session = parts
            .extensions
            .get::<Session>()
            .cloned()
            .ok_or(MissiveError::SessionUnavailable)?;
        let cache = parts
            .extensions
            .get::<JmapClientCache>()
            .ok_or(MissiveError::SessionUnavailable)?;
        let (client, lifetime) = cache.authenticate(session).await?;
        parts.extensions.insert(lifetime);
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acton_service::prelude::async_trait;
    use acton_service::session::{Expiry, MemoryStore};
    use axum::{Json, Router, routing::get};
    use serde_json::json;
    use std::time::Duration;
    use tokio::time::timeout;
    use tower_sessions_core::session::Record;
    use tower_sessions_core::session_store::{self, SessionStore};

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    async fn client(password: &str) -> TestResult<Client> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let router = Router::new().route(
            "/.well-known/jmap",
            get(async || {
                Json(json!({
                    "username": "user", "accounts": {}, "primaryAccounts": {}, "capabilities": {},
                    "apiUrl": "/api", "downloadUrl": "/download", "uploadUrl": "/upload",
                    "eventSourceUrl": "/events", "state": "1"
                }))
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        let client = Client::new()
            .credentials(("user", password))
            .connect(&url)
            .await;
        server.abort();
        Ok(client?)
    }

    #[tokio::test]
    async fn rotated_credentials_are_isolated_and_absent_from_storage() -> TestResult {
        let store = Arc::new(MemoryStore::default());
        let cache = JmapClientCache::default();
        let first = Session::new(None, store.clone(), None);
        let second = Session::new(None, store.clone(), None);
        cache
            .login(&first, "user".into(), client("before").await?)
            .await?;
        cache
            .login(&second, "user".into(), client("after").await?)
            .await?;

        let id = first.id().ok_or("missing ID")?;
        let record = store.load(&id).await?.ok_or("missing session")?;
        assert_eq!(json!(record.data), json!({"missive.authenticated": true}));
        let (old, lifetime) = cache
            .authenticate(Session::new(Some(id), store.clone(), None))
            .await?;
        let (new, _) = cache.authenticate(second.clone()).await?;
        assert_ne!(
            old.0.headers()["authorization"],
            new.0.headers()["authorization"]
        );

        cache.logout(&first).await?;
        timeout(Duration::from_secs(1), lifetime.ended()).await?;
        assert!(store.load(&id).await?.is_none());
        assert!(cache.authenticate(second.clone()).await.is_ok());
        assert!(matches!(
            JmapClientCache::default().authenticate(second).await,
            Err(MissiveError::SessionRequired)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn reauthentication_rotates_the_id_and_revokes_the_old_login() -> TestResult {
        let cache = JmapClientCache::default();
        let store = Arc::new(MemoryStore::default());
        let session = Session::new(None, store.clone(), None);
        cache
            .login(&session, "user".into(), client("before").await?)
            .await?;
        let id = session.id().ok_or("missing ID")?;
        let (_, old) = cache.authenticate(session.clone()).await?;
        let next = Session::new(Some(id), store.clone(), None);
        cache
            .login(&next, "user".into(), client("after").await?)
            .await?;
        timeout(Duration::from_secs(1), old.ended()).await?;
        assert_ne!(Some(id), next.id());
        assert!(store.load(&id).await?.is_none());
        assert!(matches!(
            cache.authenticate(session).await,
            Err(MissiveError::SessionRequired)
        ));
        assert!(cache.authenticate(next).await.is_ok());
        Ok(())
    }

    #[tokio::test]
    async fn expiry_evicts_idle_client_and_ends_streams() -> TestResult {
        let cache = JmapClientCache::default();
        let expiry = Expiry::OnInactivity(Duration::from_millis(100).try_into()?);
        let session = Session::new(None, Arc::new(MemoryStore::default()), Some(expiry));
        cache
            .login(&session, "user".into(), client("test").await?)
            .await?;
        let (_, lifetime) = cache.authenticate(session.clone()).await?;
        timeout(Duration::from_secs(2), lifetime.ended()).await?;
        assert!(cache.0.is_empty());
        assert!(matches!(
            cache.authenticate(session).await,
            Err(MissiveError::SessionRequired)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn missing_backend_record_revokes_the_cached_login() -> TestResult {
        let store = Arc::new(MemoryStore::default());
        let cache = JmapClientCache::default();
        let session = Session::new(None, store.clone(), None);
        cache
            .login(&session, "user".into(), client("test").await?)
            .await?;
        let (_, lifetime) = cache.authenticate(session.clone()).await?;
        let id = session.id().ok_or("missing ID")?;
        store.delete(&id).await?;
        let next = Session::new(Some(id), store, None);
        assert!(matches!(
            cache.authenticate(next).await,
            Err(MissiveError::SessionRequired)
        ));
        timeout(Duration::from_secs(1), lifetime.ended()).await?;
        assert!(cache.0.is_empty());
        Ok(())
    }

    #[derive(Debug)]
    struct Unavailable;

    #[async_trait]
    impl SessionStore for Unavailable {
        async fn save(&self, _: &Record) -> session_store::Result<()> {
            Err(session_store::Error::Backend("save failed".into()))
        }

        async fn load(&self, _: &Id) -> session_store::Result<Option<Record>> {
            Err(session_store::Error::Backend("load failed".into()))
        }

        async fn delete(&self, _: &Id) -> session_store::Result<()> {
            Err(session_store::Error::Backend("delete failed".into()))
        }
    }

    #[tokio::test]
    async fn unavailable_store_fails_closed_and_logout_still_revokes() -> TestResult {
        let cache = JmapClientCache::default();
        let unavailable = Arc::new(Unavailable);
        let session = Session::new(None, unavailable.clone(), None);
        assert_eq!(
            cache
                .login(&session, "user".into(), client("test").await?)
                .await,
            Err(MissiveError::SessionUnavailable)
        );
        assert!(cache.0.is_empty());

        let active = Session::new(None, Arc::new(MemoryStore::default()), None);
        cache
            .login(&active, "user".into(), client("test").await?)
            .await?;
        let failed = Session::new(active.id(), unavailable, None);
        assert!(matches!(
            cache.authenticate(failed.clone()).await,
            Err(MissiveError::SessionUnavailable)
        ));
        assert_eq!(
            cache.logout(&failed).await,
            Err(MissiveError::SessionUnavailable)
        );
        assert!(matches!(
            cache.authenticate(active).await,
            Err(MissiveError::SessionRequired)
        ));
        Ok(())
    }
}
