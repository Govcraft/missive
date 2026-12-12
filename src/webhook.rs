use std::time::Duration;

use acton_service::prelude::*;
use futures_util::StreamExt;
use hmac::{Hmac, Mac};
use jmap_client::{
    DataType, Get,
    client::Client,
    email::{self, Email, EmailAddress},
    event_source::PushNotification,
};
use sha2::Sha256;

use crate::config::WebhookConfig;
use crate::jmap::{self, JmapUrl};

type HmacSha256 = Hmac<Sha256>;

// ---------------------------------------------------------------------------
// Payload types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize)]
pub struct WebhookPayload {
    pub event: &'static str,
    pub email_id: String,
    pub message_id: Vec<String>,
    pub thread_id: Option<String>,
    pub mailbox_ids: Vec<String>,
    pub subject: Option<String>,
    pub from: Vec<AddressPayload>,
    pub to: Vec<AddressPayload>,
    pub cc: Vec<AddressPayload>,
    pub reply_to: Vec<AddressPayload>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
    pub preview: Option<String>,
    pub body_text: Option<String>,
    pub has_attachment: bool,
    pub sent_at: Option<i64>,
    pub received_at: Option<i64>,
    pub keywords: Vec<String>,
    pub size: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AddressPayload {
    pub name: Option<String>,
    pub email: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DeletedPayload {
    pub event: &'static str,
    pub email_id: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(untagged)]
pub enum WebhookEvent<'a> {
    Full(&'a WebhookPayload),
    Deleted(&'a DeletedPayload),
}

// ---------------------------------------------------------------------------
// Pure functions
// ---------------------------------------------------------------------------

pub fn email_to_webhook_payload(
    email: &Email<Get>,
    include_body: bool,
    event: &'static str,
) -> Option<WebhookPayload> {
    let email_id = email.id()?.to_string();

    let body_text = if include_body {
        extract_text_body(email)
    } else {
        None
    };

    Some(WebhookPayload {
        event,
        email_id,
        message_id: email
            .message_id()
            .unwrap_or_default()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        thread_id: email.thread_id().map(str::to_string),
        mailbox_ids: email
            .mailbox_ids()
            .into_iter()
            .map(str::to_string)
            .collect(),
        subject: email.subject().map(str::to_string),
        from: addresses_to_payload(email.from()),
        to: addresses_to_payload(email.to()),
        cc: addresses_to_payload(email.cc()),
        reply_to: addresses_to_payload(email.reply_to()),
        in_reply_to: email
            .in_reply_to()
            .unwrap_or_default()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        references: email
            .references()
            .unwrap_or_default()
            .iter()
            .map(|s| s.to_string())
            .collect(),
        preview: email.preview().map(str::to_string),
        body_text,
        has_attachment: email.has_attachment(),
        sent_at: email.sent_at(),
        received_at: email.received_at(),
        keywords: email.keywords().into_iter().map(str::to_string).collect(),
        size: email.size(),
    })
}

pub fn addresses_to_payload(addrs: Option<&[EmailAddress<Get>]>) -> Vec<AddressPayload> {
    addrs
        .unwrap_or_default()
        .iter()
        .map(|a| AddressPayload {
            name: a.name().map(str::to_string),
            email: a.email().to_string(),
        })
        .collect()
}

pub fn sign_payload(body: &[u8], secret: &str) -> String {
    // HmacSha256::new_from_slice only fails for invalid key length,
    // which cannot happen with HMAC-SHA256 (accepts any length).
    let Ok(mut mac) = HmacSha256::new_from_slice(secret.as_bytes()) else {
        unreachable!("HMAC-SHA256 accepts any key length");
    };
    mac.update(body);
    let result = mac.finalize();
    format!("sha256={}", hex::encode(result.into_bytes()))
}

fn extract_text_body(email: &Email<Get>) -> Option<String> {
    let text_parts = email.text_body()?;
    for part in text_parts {
        if let Some(part_id) = part.part_id()
            && let Some(body_value) = email.body_value(part_id)
        {
            return Some(body_value.value().to_string());
        }
    }
    None
}

fn classify_email_change(notification: &PushNotification) -> bool {
    match notification {
        PushNotification::StateChange(changes) => {
            changes.has_type(DataType::Email) || changes.has_type(DataType::EmailDelivery)
        }
        _ => false,
    }
}

fn webhook_email_properties(include_body: bool) -> Vec<email::Property> {
    let mut props = vec![
        email::Property::Id,
        email::Property::ThreadId,
        email::Property::MailboxIds,
        email::Property::Keywords,
        email::Property::Size,
        email::Property::ReceivedAt,
        email::Property::MessageId,
        email::Property::From,
        email::Property::To,
        email::Property::Cc,
        email::Property::ReplyTo,
        email::Property::InReplyTo,
        email::Property::References,
        email::Property::Subject,
        email::Property::Preview,
        email::Property::HasAttachment,
        email::Property::SentAt,
    ];
    if include_body {
        props.push(email::Property::TextBody);
        props.push(email::Property::BodyValues);
    }
    props
}

// ---------------------------------------------------------------------------
// Async helpers
// ---------------------------------------------------------------------------

mod journal;

use crate::jmap::EmailId;
use journal::{Checkpoint, Journal, Kind};
use std::collections::HashMap;

const INITIAL_DELAY: Duration = Duration::from_secs(1);

fn next_delay(delay: Duration) -> Duration {
    (delay * 2).min(Duration::from_secs(60))
}

async fn wait_to_retry(delay: &mut Duration, error: anyhow::Error) {
    warn!("webhook: {error}, retrying in {}s", delay.as_secs());
    tokio::time::sleep(*delay).await;
    *delay = next_delay(*delay);
}

async fn post_webhook(
    http: &reqwest::Client,
    config: &WebhookConfig,
    key: &str,
    body: &[u8],
) -> anyhow::Result<()> {
    let mut request = http
        .post(&config.url)
        .header("Content-Type", "application/json")
        .header("Idempotency-Key", key)
        .body(body.to_vec());

    if let Some(secret) = &config.secret {
        request = request.header("X-Signature", sign_payload(body, secret));
    }

    let status = request
        .send()
        .await
        .map_err(reqwest::Error::without_url)?
        .status();
    anyhow::ensure!(status.is_success(), "POST returned {status}");
    Ok(())
}

fn incoming(mailbox_ids: &[&str], keywords: &[&str], mailboxes: &[jmap::MailboxInfo]) -> bool {
    if keywords.iter().any(|k| k.eq_ignore_ascii_case("$draft")) {
        return false;
    }
    let mut inbox = false;
    for mailbox in mailboxes {
        if mailbox_ids.contains(&mailbox.id.as_str()) {
            match mailbox.role.as_str() {
                "inbox" => inbox = true,
                "sent" | "drafts" => return false,
                _ => {}
            }
        }
    }
    inbox
}

type Emails = HashMap<EmailId, Email<Get>>;

async fn fetch_emails(
    jmap: &Client,
    page: &Checkpoint,
    include_body: bool,
) -> anyhow::Result<Emails> {
    let ids = page
        .pending
        .iter()
        .filter(|d| d.kind != Kind::Deleted)
        .map(|d| d.id.as_str())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut request = jmap.build();
    let get_request = request.get_email().ids(ids.iter().copied());
    get_request.properties(webhook_email_properties(include_body));
    if include_body {
        get_request.arguments().fetch_text_body_values(true);
    }
    let mut response = request.send_get_email().await?;
    let mut emails = Emails::new();
    for email in response.take_list() {
        let id = email
            .id()
            .ok_or_else(|| anyhow::anyhow!("Email/get returned a missing ID"))?;
        emails.insert(EmailId::from(id), email);
    }
    for id in ids {
        if !emails.contains_key(&EmailId::from(id)) {
            anyhow::ensure!(
                response.not_found().iter().any(|missing| missing == id),
                "incomplete Email/get response"
            );
            warn!("webhook: email {id} no longer available in JMAP");
        }
    }
    Ok(emails)
}

async fn deliver_page(
    http: &reqwest::Client,
    config: &WebhookConfig,
    journal: &Journal,
    page: &mut Checkpoint,
    emails: &Emails,
) -> anyhow::Result<()> {
    while let Some(delivery) = page.pending.front() {
        let event = delivery.kind.event();
        let body = if delivery.kind == Kind::Deleted {
            Some(serde_json::to_vec(&WebhookEvent::Deleted(
                &DeletedPayload {
                    event,
                    email_id: delivery.id.to_string(),
                },
            ))?)
        } else if let Some(email) = emails.get(&delivery.id) {
            let payload = email_to_webhook_payload(email, config.include_body, event)
                .ok_or_else(|| anyhow::anyhow!("missing email ID"))?;
            Some(serde_json::to_vec(&WebhookEvent::Full(&payload))?)
        } else {
            // Email/get explicitly reported notFound. No body is retained on disk.
            None
        };
        if let Some(body) = body {
            let key = journal.key(&page.state, delivery)?;
            let mut delay = INITIAL_DELAY;
            while let Err(error) = post_webhook(http, config, &key, &body).await {
                wait_to_retry(&mut delay, error).await;
            }
        }
        page.pending.pop_front();
        // A failed disk write must retry the acknowledgement, not the POST.
        let mut delay = INITIAL_DELAY;
        while let Err(error) = journal.save(page).await {
            wait_to_retry(&mut delay, error).await;
        }
    }
    Ok(())
}

async fn process_email_changes(
    jmap: &Client,
    http: &reqwest::Client,
    config: &WebhookConfig,
    journal: &Journal,
    page: &mut Checkpoint,
) -> anyhow::Result<()> {
    if !page.pending.is_empty() {
        let emails = fetch_emails(jmap, page, config.include_body).await?;
        deliver_page(http, config, journal, page, &emails).await?;
    }

    loop {
        let changes = jmap.email_changes(&page.state, Some(64)).await?;
        if changes.new_state() == page.state {
            anyhow::ensure!(
                !changes.has_more_changes(),
                "Email/changes made no progress"
            );
            return Ok(());
        }
        let mut next = Checkpoint::page(
            changes.new_state(),
            changes.created(),
            changes.updated(),
            changes.destroyed(),
        );
        let emails = fetch_emails(jmap, &next, config.include_body).await?;
        if !changes.created().is_empty() {
            let mailboxes = jmap::fetch_mailboxes(jmap).await?;
            next.pending.retain(|d| {
                d.kind != Kind::Received
                    || emails.get(&d.id).is_some_and(|email| {
                        incoming(&email.mailbox_ids(), &email.keywords(), &mailboxes)
                    })
            });
        }

        // Persist the cursor and its work together before sending anything.
        journal.save(&next).await?;
        *page = next;
        deliver_page(http, config, journal, page, &emails).await?;
        if !changes.has_more_changes() {
            return Ok(());
        }
    }
}

pub async fn run_webhook_worker(jmap_url: JmapUrl, config: WebhookConfig) -> anyhow::Result<()> {
    let jmap = jmap::create_client(&jmap_url, &config.jmap_username, &config.jmap_password).await?;
    let journal = Journal::open(
        &config.state_dir,
        jmap_url.as_str(),
        jmap.default_account_id(),
        &config.url,
    )?;
    let mut page = match journal.load()? {
        Some(page) => page,
        None => {
            let state = jmap::get_email_state(&jmap).await?;
            let page = Checkpoint::page(&state, &[], &[], &[]);
            journal.save(&page).await?;
            page
        }
    };

    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;
    let mut catch_up = async || {
        let mut delay = INITIAL_DELAY;
        while let Err(error) =
            process_email_changes(&jmap, &http, &config, &journal, &mut page).await
        {
            wait_to_retry(&mut delay, error).await;
        }
    };
    let mut delay = INITIAL_DELAY;
    loop {
        // Recover even while EventSource is unavailable.
        catch_up().await;
        match jmap
            .event_source(
                Some([DataType::Email, DataType::EmailDelivery]),
                false,
                Some(config.ping_interval),
                None,
            )
            .await
        {
            Ok(stream) => {
                let mut stream = std::pin::pin!(stream);
                // Close the race between the last read and subscribing.
                catch_up().await;
                while let Some(event) = stream.next().await {
                    match event {
                        Ok(notification) => {
                            delay = INITIAL_DELAY;
                            if classify_email_change(&notification) {
                                catch_up().await;
                            }
                        }
                        Err(error) => {
                            warn!("webhook: EventSource error: {error}");
                            break;
                        }
                    }
                }
            }
            Err(error) => warn!("webhook: failed to open EventSource: {error}"),
        }
        tokio::time::sleep(delay).await;
        delay = next_delay(delay);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jmap_client::event_source::Changes;

    #[test]
    fn test_sign_payload_sha256_format() {
        let signature = sign_payload(b"hello world", "secret");
        assert!(signature.starts_with("sha256="));
        // known HMAC-SHA256 of "hello world" with key "secret"
        assert_eq!(
            signature,
            "sha256=734cc62f32841568f45715aeb9f4d7891324e6d948e4c6c60c0621cdac48623a"
        );
    }

    #[test]
    fn test_sign_payload_empty_body() {
        let signature = sign_payload(b"", "secret");
        assert!(signature.starts_with("sha256="));
        assert_eq!(signature.len(), "sha256=".len() + 64);
    }

    #[test]
    fn test_addresses_to_payload_none() {
        let result = addresses_to_payload(None);
        assert!(result.is_empty());
    }

    #[test]
    fn test_addresses_to_payload_empty() {
        let result = addresses_to_payload(Some(&[]));
        assert!(result.is_empty());
    }

    fn make_state_change(types: &[DataType]) -> PushNotification {
        let account_changes = types
            .iter()
            .map(|dt| (dt.clone(), "state-1".to_string()))
            .collect();
        let changes = [("account-1".to_string(), account_changes)]
            .into_iter()
            .collect();
        PushNotification::StateChange(Changes::new(None, changes))
    }

    #[test]
    fn test_classify_email_change_true_for_email() {
        let notification = make_state_change(&[DataType::Email]);
        assert!(classify_email_change(&notification));
    }

    #[test]
    fn test_classify_email_change_true_for_delivery() {
        let notification = make_state_change(&[DataType::EmailDelivery]);
        assert!(classify_email_change(&notification));
    }

    #[test]
    fn test_classify_email_change_false_for_mailbox() {
        let notification = make_state_change(&[DataType::Mailbox]);
        assert!(!classify_email_change(&notification));
    }

    #[test]
    fn test_classify_email_change_false_for_empty() {
        let notification = make_state_change(&[]);
        assert!(!classify_email_change(&notification));
    }

    #[test]
    fn test_webhook_email_properties_without_body() {
        let props = webhook_email_properties(false);
        assert!(!props.contains(&email::Property::TextBody));
        assert!(!props.contains(&email::Property::BodyValues));
        assert!(props.contains(&email::Property::Subject));
    }

    #[test]
    fn test_webhook_email_properties_with_body() {
        let props = webhook_email_properties(true);
        assert!(props.contains(&email::Property::TextBody));
        assert!(props.contains(&email::Property::BodyValues));
    }

    #[test]
    fn test_deleted_payload_serialization() -> serde_json::Result<()> {
        let payload = DeletedPayload {
            event: "email.deleted",
            email_id: "abc-123".to_string(),
        };
        let json = serde_json::to_value(&payload)?;
        assert_eq!(json["event"], "email.deleted");
        assert_eq!(json["email_id"], "abc-123");
        assert_eq!(json.as_object().map(|obj| obj.len()), Some(2));
        Ok(())
    }

    #[test]
    fn test_webhook_event_deleted_serializes_flat() -> serde_json::Result<()> {
        let payload = DeletedPayload {
            event: "email.deleted",
            email_id: "xyz-789".to_string(),
        };
        let event = WebhookEvent::Deleted(&payload);
        let json = serde_json::to_value(&event)?;
        assert_eq!(json["event"], "email.deleted");
        assert_eq!(json["email_id"], "xyz-789");
        assert_eq!(json.as_object().map(|obj| obj.len()), Some(2));
        Ok(())
    }

    #[test]
    fn test_sign_deleted_payload() -> serde_json::Result<()> {
        let payload = DeletedPayload {
            event: "email.deleted",
            email_id: "test-id".to_string(),
        };
        let body = serde_json::to_vec(&payload)?;
        let signature = sign_payload(&body, "secret");
        assert!(signature.starts_with("sha256="));
        assert_eq!(signature.len(), "sha256=".len() + 64);
        Ok(())
    }

    #[test]
    fn received_only_for_nondraft_inbox_mail() {
        let mailboxes = ["inbox", "sent", "drafts", "archive"].map(|role| jmap::MailboxInfo {
            id: jmap::MailboxId::from(role),
            role: role.into(),
            name: String::new(),
            unread_count: 0,
            parent_id: None,
            depth: 0,
        });
        assert!(incoming(&["inbox"], &["$seen"], &mailboxes));
        assert!(!incoming(&["inbox"], &["$Draft"], &mailboxes));
        assert!(!incoming(&["sent", "inbox"], &[], &mailboxes));
        assert!(!incoming(&["drafts", "inbox"], &[], &mailboxes));
        assert!(!incoming(&["archive"], &[], &mailboxes));
    }

    #[test]
    fn backoff_is_bounded() {
        let delays = std::iter::successors(Some(INITIAL_DELAY), |d| Some(next_delay(*d)))
            .take(9)
            .map(|d| d.as_secs())
            .collect::<Vec<_>>();
        assert_eq!(delays, [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    }

    #[tokio::test]
    async fn partial_delivery_recovers_after_restart_and_retries_without_new_mail()
    -> anyhow::Result<()> {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let dir = tempfile::tempdir()?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let config: WebhookConfig = serde_json::from_value(serde_json::json!({
            "url": format!("http://{}/", listener.local_addr()?),
            "secret": "example",
        }))?;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let attempts = Arc::new(AtomicUsize::new(0));
        let receiver = Router::new().route(
            "/",
            axum::routing::post(move |headers: HeaderMap, body: Bytes| {
                let tx = tx.clone();
                let n = attempts.fetch_add(1, Ordering::SeqCst);
                async move {
                    let _ = tx.send((headers, body));
                    match n {
                        1 | 2 => StatusCode::SERVICE_UNAVAILABLE,
                        _ => StatusCode::ACCEPTED,
                    }
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, receiver).await });
        let http = reqwest::Client::builder().no_proxy().build()?;
        let open = || Journal::open(dir.path(), "source", "account", &config.url);
        let emails = Emails::new();
        let journal = open()?;
        let mut page = Checkpoint::page("s1", &[], &[], &["a".into(), "b".into(), "b".into()]);
        journal.save(&page).await?;

        // Simulate interruption during the second POST, before acknowledgement.
        let (first, failed) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                result = deliver_page(&http, &config, &journal, &mut page, &emails) => {
                    anyhow::bail!("delivery ended prematurely: {result:?}");
                }
                requests = async { (rx.recv().await, rx.recv().await) } => {
                    Ok((requests.0.ok_or_else(|| anyhow::anyhow!("missing POST"))?,
                        requests.1.ok_or_else(|| anyhow::anyhow!("missing POST"))?))
                }
            }
        })
        .await??;
        drop(journal);

        let journal = open()?;
        let mut restored = journal
            .load()?
            .ok_or_else(|| anyhow::anyhow!("missing checkpoint"))?;
        assert_eq!(restored.pending.len(), 1);
        assert_eq!(restored.pending[0].id.as_str(), "b");
        tokio::time::timeout(
            Duration::from_secs(5),
            deliver_page(&http, &config, &journal, &mut restored, &emails),
        )
        .await??;
        let retry = rx.try_recv()?;
        let success = rx.try_recv()?;
        assert!(rx.try_recv().is_err());
        assert_ne!(first.0["Idempotency-Key"], failed.0["Idempotency-Key"]);
        for request in [retry, success] {
            assert_eq!(request.0["Idempotency-Key"], failed.0["Idempotency-Key"]);
            assert_eq!(request.1, failed.1);
            assert_eq!(
                request.0["X-Signature"],
                sign_payload(&request.1, "example")
            );
        }
        assert!(
            journal
                .load()?
                .is_some_and(|p| p.pending.is_empty() && p.state == "s1")
        );
        server.abort();
        Ok(())
    }
}
