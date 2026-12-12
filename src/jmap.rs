use std::collections::HashMap;

use acton_service::prelude::{debug, error, info, trace};
use chrono::{DateTime, Local};
use jmap_client::{
    Set,
    client::Client,
    core::query::{Filter, QueryResponse},
    email::{self, Email, EmailAddress, EmailBodyPart},
    identity,
    mailbox::{self, Role},
};

use serde::{Deserialize, Serialize};

use crate::error::{JmapErrorKind, MissiveError};
use crate::sanitize::sanitize_email_html;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery(String);

impl SearchQuery {
    pub fn new(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(Self(trimmed.to_string()))
        }
    }
}

impl std::fmt::Display for SearchQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SearchQuery {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

fn build_email_filter(
    mailbox_id: &MailboxId,
    search: Option<&SearchQuery>,
) -> jmap_client::core::query::Filter<email::query::Filter> {
    let mailbox = email::query::Filter::in_mailbox(mailbox_id.as_str());
    match search {
        Some(q) => {
            jmap_client::core::query::Filter::and([mailbox, email::query::Filter::text(q.as_ref())])
        }
        None => mailbox.into(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JmapUrlError(String);

impl std::fmt::Display for JmapUrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid JMAP URL: {}", self.0)
    }
}

impl std::error::Error for JmapUrlError {}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JmapUrl(String);

impl JmapUrl {
    pub fn parse(s: &str) -> Result<Self, JmapUrlError> {
        if s.is_empty() {
            return Ok(Self(String::new()));
        }
        if !s.contains("://") {
            return Err(JmapUrlError(
                "URL must include a scheme (e.g., https://)".to_string(),
            ));
        }
        let after_scheme = s.split("://").nth(1).unwrap_or("");
        let host = after_scheme.split('/').next().unwrap_or("");
        if host.is_empty() {
            return Err(JmapUrlError("URL must include a host".to_string()));
        }
        Ok(Self(s.to_string()))
    }

    pub fn validate(&self) -> Result<(), JmapUrlError> {
        if self.0.is_empty() {
            return Ok(());
        }
        Self::parse(&self.0)?;
        Ok(())
    }

    pub fn host(&self) -> &str {
        self.0
            .split("://")
            .nth(1)
            .unwrap_or(&self.0)
            .split('/')
            .next()
            .unwrap_or(&self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::str::FromStr for JmapUrl {
    type Err = JmapUrlError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl std::fmt::Display for JmapUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<String> for JmapUrl {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for JmapUrl {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

macro_rules! define_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_string())
            }
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
    };
}

define_id!(MailboxId);
define_id!(EmailId);
define_id!(BlobId);
define_id!(IdentityId);

#[derive(Debug, Clone)]
pub struct IdentityInfo {
    pub id: IdentityId,
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone)]
pub struct MailboxInfo {
    pub id: MailboxId,
    pub name: String,
    pub role: String,
    pub unread_count: usize,
    pub parent_id: Option<MailboxId>,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct EmailSummary {
    pub id: EmailId,
    pub from: String,
    pub subject: String,
    pub received_at: String,
    pub preview: String,
    pub is_unread: bool,
    pub has_attachment: bool,
    pub is_flagged: bool,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EmailDetail {
    pub id: EmailId,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub received_at: String,
    pub body_text: String,
    pub body_html: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    pub message_id: Vec<String>,
    pub references: Vec<String>,
    pub from_email: String,
    pub to_emails: String,
    pub cc_emails: String,
    pub is_flagged: bool,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AttachmentInfo {
    pub blob_id: BlobId,
    pub name: String,
    pub size_display: String,
}

pub async fn create_client(
    jmap_url: &JmapUrl,
    username: &str,
    password: &str,
) -> Result<Client, MissiveError> {
    let host = jmap_url.host();

    trace!("Creating JMAP client: url={jmap_url}, host={host}, user={username}");

    let client = Client::new()
        .credentials((username, password))
        .follow_redirects([host])
        .connect(jmap_url.as_str())
        .await
        .map_err(|e| {
            let msg = e.to_string();
            error!("JMAP connection error: {msg} | debug: {e:?}");
            if msg.contains("401") || msg.contains("403") || msg.contains("auth") {
                MissiveError::AuthFailed
            } else {
                MissiveError::Jmap(JmapErrorKind::ConnectionFailed {
                    url: jmap_url.to_string(),
                    message: msg,
                })
            }
        })?;

    trace!("JMAP client connected successfully for user={username}");
    Ok(client)
}

pub async fn fetch_mailboxes(client: &Client) -> Result<Vec<MailboxInfo>, MissiveError> {
    trace!("Fetching mailboxes from JMAP server");
    let mut request = client.build();
    request.get_mailbox().properties([
        mailbox::Property::Id,
        mailbox::Property::Name,
        mailbox::Property::Role,
        mailbox::Property::UnreadEmails,
        mailbox::Property::ParentId,
    ]);

    let response = request.send_get_mailbox().await.map_err(|e| {
        error!("JMAP fetch mailboxes error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Mailbox/get".to_string(),
            message: e.to_string(),
        })
    })?;

    let mut mailboxes: Vec<MailboxInfo> = response
        .list()
        .iter()
        .map(|m| MailboxInfo {
            id: MailboxId::from(m.id().unwrap_or_default()),
            name: m.name().unwrap_or("(unnamed)").to_string(),
            role: role_to_string(&m.role()),
            unread_count: m.unread_emails(),
            parent_id: m.parent_id().map(|id| MailboxId::from(id.to_string())),
            depth: 0,
        })
        .collect();

    trace!("Fetched {} mailboxes from JMAP", mailboxes.len());

    compute_mailbox_depths(&mut mailboxes);
    mailboxes = sort_mailbox_tree(mailboxes);

    Ok(mailboxes)
}

fn compute_mailbox_depths(mailboxes: &mut [MailboxInfo]) {
    let id_to_parent: std::collections::HashMap<String, Option<String>> = mailboxes
        .iter()
        .map(|m| {
            (
                m.id.to_string(),
                m.parent_id.as_ref().map(|p| p.to_string()),
            )
        })
        .collect();

    for mailbox in mailboxes.iter_mut() {
        let mut depth = 0;
        let mut current = mailbox.parent_id.as_ref().map(|p| p.to_string());
        while let Some(pid) = current {
            depth += 1;
            current = id_to_parent.get(&pid).and_then(|p| p.clone());
        }
        mailbox.depth = depth;
    }
}

fn sort_mailbox_tree(mut mailboxes: Vec<MailboxInfo>) -> Vec<MailboxInfo> {
    use std::collections::HashMap;

    // Build a map of parent_id -> children, sorted by role priority then name
    mailboxes.sort_by(|a, b| {
        let a_priority = role_sort_priority(&a.role);
        let b_priority = role_sort_priority(&b.role);
        a_priority
            .cmp(&b_priority)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let mut children_map: HashMap<Option<String>, Vec<MailboxInfo>> = HashMap::new();
    for mailbox in mailboxes {
        let parent_key = mailbox.parent_id.as_ref().map(|p| p.to_string());
        children_map.entry(parent_key).or_default().push(mailbox);
    }

    let mut result = Vec::new();
    collect_children(&children_map, &None, &mut result);
    result
}

fn collect_children(
    children_map: &std::collections::HashMap<Option<String>, Vec<MailboxInfo>>,
    parent_key: &Option<String>,
    result: &mut Vec<MailboxInfo>,
) {
    if let Some(children) = children_map.get(parent_key) {
        for child in children {
            let child_id = Some(child.id.to_string());
            result.push(child.clone());
            collect_children(children_map, &child_id, result);
        }
    }
}

async fn query_emails(
    client: &Client,
    filter: Filter<email::query::Filter>,
    position: usize,
    limit: usize,
) -> Result<QueryResponse, MissiveError> {
    let mut request = client.build();
    request
        .query_email()
        .filter(filter)
        .sort([email::query::Comparator::received_at().descending()])
        .position(i32::try_from(position).map_err(|_| selection_changed())?)
        .limit(limit)
        .calculate_total(true);
    request.send_single::<QueryResponse>().await.map_err(|e| {
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Email/query".to_owned(),
            message: e.to_string(),
        })
    })
}

fn selection_changed() -> MissiveError {
    MissiveError::Jmap(JmapErrorKind::Unknown {
        message: "Selection changed. Refresh the folder and select the messages again.".into(),
    })
}

/// Snapshot every unread message matching the current mailbox and search.
pub async fn fetch_unread_ids(
    client: &Client,
    mailbox_id: &MailboxId,
    search: Option<&SearchQuery>,
) -> Result<Vec<EmailId>, MissiveError> {
    let filter = Filter::and([
        build_email_filter(mailbox_id, search),
        email::query::Filter::not_keyword("$seen").into(),
    ]);
    fetch_matching_ids(client, filter).await
}

/// Query IDs only. A server may cap a page below the requested limit, so use
/// the actual result length and never combine pages from different states.
async fn fetch_matching_ids(
    client: &Client,
    filter: Filter<email::query::Filter>,
) -> Result<Vec<EmailId>, MissiveError> {
    let mut ids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut state = None;
    let mut total = None;
    loop {
        let mut page = query_emails(client, filter.clone(), ids.len(), 500).await?;
        if usize::try_from(page.position()).ok() != Some(ids.len())
            || page.query_state().is_empty()
            || state
                .as_deref()
                .is_some_and(|previous| previous != page.query_state())
            || total
                .zip(page.total())
                .is_some_and(|(before, now)| before != now)
        {
            return Err(selection_changed());
        }
        state = Some(page.take_query_state());
        total = total.or(page.total());
        let empty = page.ids().is_empty();
        for id in page.take_ids() {
            if id.is_empty() || id.contains(',') || !seen.insert(id.clone()) {
                return Err(selection_changed());
            }
            ids.push(EmailId::from(id));
        }
        if total.is_some_and(|n| ids.len() > n || (empty && ids.len() < n)) {
            return Err(selection_changed());
        }
        if empty || total == Some(ids.len()) {
            return Ok(ids);
        }
    }
}

pub async fn fetch_emails(
    client: &Client,
    mailbox_id: &MailboxId,
    position: usize,
    limit: usize,
    search: Option<&SearchQuery>,
) -> Result<(Vec<EmailSummary>, Option<usize>), MissiveError> {
    trace!(
        "Fetching emails: mailbox_id={mailbox_id}, position={position}, limit={limit}, search={search:?}"
    );
    let query_response = query_emails(
        client,
        build_email_filter(mailbox_id, search),
        position,
        limit,
    )
    .await?;

    let ids: Vec<&str> = query_response.ids().iter().map(|s| s.as_str()).collect();
    trace!("Email query returned {} ids", ids.len());
    let total = query_response.total();
    if ids.is_empty() {
        return Ok((Vec::new(), total));
    }

    let mut request = client.build();
    let get_request = request.get_email().ids(ids.iter().copied());
    get_request.properties([
        email::Property::Id,
        email::Property::From,
        email::Property::Subject,
        email::Property::ReceivedAt,
        email::Property::Preview,
        email::Property::Keywords,
        email::Property::HasAttachment,
    ]);

    let response = request.send_get_email().await.map_err(|e| {
        error!("JMAP get emails error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Email/get".to_string(),
            message: e.to_string(),
        })
    })?;

    let emails: Vec<EmailSummary> = response
        .list()
        .iter()
        .map(|e| EmailSummary {
            id: EmailId::from(e.id().unwrap_or_default()),
            from: format_addresses(e.from()),
            subject: e.subject().unwrap_or("(no subject)").to_string(),
            received_at: format_timestamp(e.received_at().unwrap_or(0), Local::now()),
            preview: e.preview().unwrap_or_default().to_string(),
            is_unread: !e.keywords().contains(&"$seen"),
            has_attachment: e.has_attachment(),
            is_flagged: e.keywords().contains(&"$flagged"),
            keywords: extract_custom_keywords(&e.keywords()),
        })
        .collect();

    Ok((emails, total))
}

pub async fn fetch_email_detail(
    client: &Client,
    email_id: &EmailId,
) -> Result<EmailDetail, MissiveError> {
    trace!("Fetching email detail: id={email_id}");
    let mut request = client.build();
    let get_request = request.get_email().ids([email_id.as_str()]);
    get_request.properties([
        email::Property::From,
        email::Property::To,
        email::Property::Cc,
        email::Property::Subject,
        email::Property::ReceivedAt,
        email::Property::BodyValues,
        email::Property::TextBody,
        email::Property::HtmlBody,
        email::Property::Attachments,
        email::Property::MessageId,
        email::Property::References,
        email::Property::Keywords,
    ]);
    get_request.arguments().fetch_text_body_values(true);
    get_request.arguments().fetch_html_body_values(true);

    let response = request.send_get_email().await.map_err(|e| {
        error!("JMAP get email detail error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Email/get".to_string(),
            message: e.to_string(),
        })
    })?;

    let email = response.list().first().ok_or_else(|| {
        MissiveError::Jmap(JmapErrorKind::NotFound {
            resource: "Email".to_string(),
            id: email_id.to_string(),
        })
    })?;

    let body_text = extract_text_body(email);
    let cid_map = build_cid_map(email);
    let body_html = extract_html_body(email, &cid_map);

    let attachments = email
        .attachments()
        .unwrap_or_default()
        .iter()
        .filter_map(|part| {
            if part.content_id().is_some() {
                return None;
            }
            let blob_id = BlobId::from(part.blob_id()?.to_string());
            Some(AttachmentInfo {
                name: part.name().unwrap_or("attachment").to_string(),
                size_display: format_file_size(part.size()),
                blob_id,
            })
        })
        .collect();

    Ok(EmailDetail {
        id: email_id.clone(),
        from: format_addresses(email.from()),
        to: format_addresses(email.to()),
        cc: format_addresses(email.cc()),
        subject: email.subject().unwrap_or("(no subject)").to_string(),
        received_at: format_timestamp(email.received_at().unwrap_or(0), Local::now()),
        body_text,
        body_html,
        attachments,
        message_id: email.message_id().unwrap_or_default().to_vec(),
        references: email.references().unwrap_or_default().to_vec(),
        from_email: format_addresses_raw(email.from()),
        to_emails: format_addresses_raw(email.to()),
        cc_emails: format_addresses_raw(email.cc()),
        is_flagged: email.keywords().contains(&"$flagged"),
        keywords: extract_custom_keywords(&email.keywords()),
    })
}

pub fn format_file_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub async fn download_blob(client: &Client, blob_id: &BlobId) -> Result<Vec<u8>, MissiveError> {
    trace!("Downloading blob: id={blob_id}");
    client.download(blob_id.as_str()).await.map_err(|e| {
        error!("JMAP blob download error: {e}");
        MissiveError::Jmap(JmapErrorKind::BlobDownloadFailed {
            blob_id: blob_id.to_string(),
            message: e.to_string(),
        })
    })
}

#[derive(Debug, Clone)]
pub struct UploadedAttachment {
    pub blob_id: BlobId,
    pub name: String,
    pub content_type: String,
}

pub async fn upload_blob(
    client: &Client,
    data: Vec<u8>,
    content_type: Option<&str>,
) -> Result<BlobId, MissiveError> {
    debug!("Uploading blob: {} bytes", data.len());
    let response = client.upload(None, data, content_type).await.map_err(|e| {
        error!("JMAP blob upload error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "blob/upload".to_string(),
            message: e.to_string(),
        })
    })?;
    let blob_id = BlobId::from(response.blob_id());
    info!(
        "Blob uploaded successfully: id={blob_id}, server_size={}",
        response.size()
    );
    Ok(blob_id)
}

pub async fn fetch_identities(client: &Client) -> Result<Vec<IdentityInfo>, MissiveError> {
    trace!("Fetching identities from JMAP server");
    let mut request = client.build();
    request.get_identity().properties([
        identity::Property::Id,
        identity::Property::Name,
        identity::Property::Email,
    ]);

    let response = request.send_get_identity().await.map_err(|e| {
        error!("JMAP fetch identities error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Identity/get".to_string(),
            message: e.to_string(),
        })
    })?;

    let identities: Vec<IdentityInfo> = response
        .list()
        .iter()
        .map(|i| IdentityInfo {
            id: IdentityId::from(i.id().unwrap_or_default()),
            name: i.name().unwrap_or_default().to_string(),
            email: i.email().unwrap_or_default().to_string(),
        })
        .collect();

    trace!("Fetched {} identities from JMAP", identities.len());
    Ok(identities)
}

#[derive(Default)]
pub struct ThreadingHeaders<'a> {
    pub in_reply_to: Option<&'a str>,
    pub references: Option<&'a str>,
}

pub struct EmailContent<'a> {
    pub from_email: &'a str,
    pub to: &'a str,
    pub cc: &'a str,
    pub bcc: &'a str,
    pub subject: &'a str,
    pub body_text: &'a str,
    pub body_html: Option<&'a str>,
    pub threading: &'a ThreadingHeaders<'a>,
    pub attachments: Vec<UploadedAttachment>,
}

/// Build an `EmailBodyPart` with `disposition: "attachment"` set.
///
/// The `jmap-client` crate lacks a `disposition()` setter on `EmailBodyPart<Set>`,
/// so we construct the part via serde deserialization from a JSON object instead.
fn build_attachment_body_part(att: &UploadedAttachment) -> EmailBodyPart {
    serde_json::from_value(serde_json::json!({
        "blobId": att.blob_id.to_string(),
        "name": att.name,
        "type": att.content_type,
        "disposition": "attachment"
    }))
    .unwrap_or_else(|e| {
        error!("Failed to build attachment body part: {e}");
        EmailBodyPart::new()
            .blob_id(att.blob_id.to_string())
            .name(&att.name)
            .content_type(&att.content_type)
            .into()
    })
}

fn set_email_body(email: &mut Email<Set>, body_text: &str, body_html: Option<&str>) {
    match body_html {
        Some(html) => {
            let plain =
                html2text::from_read(html.as_bytes(), 78).unwrap_or_else(|_| body_text.to_string());
            email
                .body_value("text_body".to_string(), plain.as_str())
                .text_body(
                    EmailBodyPart::new()
                        .content_type("text/plain")
                        .part_id("text_body"),
                )
                .body_value("html_body".to_string(), html)
                .html_body(
                    EmailBodyPart::new()
                        .content_type("text/html")
                        .part_id("html_body"),
                );
        }
        None => {
            email.body_value("body".to_string(), body_text).text_body(
                EmailBodyPart::new()
                    .content_type("text/plain")
                    .part_id("body"),
            );
        }
    }
}

fn parse_recipient_emails(input: &str) -> Vec<&str> {
    input
        .split(',')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_address_list(input: &str) -> Vec<EmailAddress> {
    parse_recipient_emails(input)
        .into_iter()
        .map(EmailAddress::from)
        .collect()
}

pub async fn save_draft(client: &Client, content: &EmailContent<'_>) -> Result<(), MissiveError> {
    let mailboxes = fetch_mailboxes(client).await?;
    let drafts_id = mailboxes
        .iter()
        .find(|m| m.role == "drafts")
        .map(|m| m.id.as_str().to_string())
        .ok_or_else(|| {
            MissiveError::Jmap(JmapErrorKind::NoMailbox {
                role: "drafts".to_string(),
            })
        })?;

    let mut request = client.build();
    let email = request.set_email().create();
    email
        .mailbox_ids([&drafts_id])
        .from([EmailAddress::from(content.from_email)])
        .subject(content.subject)
        .keywords(["$draft"]);
    set_email_body(email, content.body_text, content.body_html);

    let to_addrs = parse_address_list(content.to);
    if !to_addrs.is_empty() {
        email.to(to_addrs);
    }

    let cc_addrs = parse_address_list(content.cc);
    if !cc_addrs.is_empty() {
        email.cc(cc_addrs);
    }

    let bcc_addrs = parse_address_list(content.bcc);
    if !bcc_addrs.is_empty() {
        email.bcc(bcc_addrs);
    }

    if let Some(irt) = content.threading.in_reply_to.filter(|s| !s.is_empty()) {
        let ids: Vec<String> = irt.split_whitespace().map(String::from).collect();
        email.in_reply_to(ids);
    }
    if let Some(refs) = content.threading.references.filter(|s| !s.is_empty()) {
        let ids: Vec<String> = refs.split_whitespace().map(String::from).collect();
        email.references(ids);
    }

    debug!(
        "save_draft: adding {} attachment(s) to JMAP request",
        content.attachments.len()
    );
    for att in &content.attachments {
        debug!(
            "save_draft JMAP: blob_id={}, name={}, type={}",
            att.blob_id, att.name, att.content_type
        );
        email.attachment(build_attachment_body_part(att));
    }

    let response = request.send_set_email().await.map_err(email_set_error)?;
    created_email_id(response)?;
    Ok(())
}

fn created_email_id(
    mut response: jmap_client::core::response::EmailSetResponse,
) -> Result<String, MissiveError> {
    let email = response.created("c0").map_err(email_set_error)?;
    email
        .id()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            MissiveError::Jmap(JmapErrorKind::QueryFailed {
                method: "Email/set".into(),
                message: "Created email has no ID".into(),
            })
        })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SubmissionOutcome {
    Sent,
    SentButFilingUnconfirmed,
}

pub async fn send_email(
    client: &Client,
    identity_id: &IdentityId,
    content: &EmailContent<'_>,
) -> Result<SubmissionOutcome, MissiveError> {
    let to_addrs = parse_address_list(content.to);
    if to_addrs.is_empty() {
        return Err(MissiveError::Jmap(JmapErrorKind::NoRecipient));
    }

    // Find Drafts and Sent mailboxes
    let mailboxes = fetch_mailboxes(client).await?;
    let drafts_id = mailboxes
        .iter()
        .find(|m| m.role == "drafts")
        .map(|m| m.id.as_str().to_string())
        .ok_or_else(|| {
            MissiveError::Jmap(JmapErrorKind::NoMailbox {
                role: "drafts".to_string(),
            })
        })?;
    let sent_id = mailboxes
        .iter()
        .find(|m| m.role == "sent")
        .map(|m| m.id.as_str().to_string())
        .ok_or_else(|| {
            MissiveError::Jmap(JmapErrorKind::NoMailbox {
                role: "sent".to_string(),
            })
        })?;

    // Step 1: Create email via Email/set (placed in Drafts initially)
    let mut request = client.build();
    let email = request.set_email().create();
    email
        .mailbox_ids([&drafts_id])
        .from([EmailAddress::from(content.from_email)])
        .to(to_addrs)
        .subject(content.subject);
    set_email_body(email, content.body_text, content.body_html);

    let cc_addrs = parse_address_list(content.cc);
    if !cc_addrs.is_empty() {
        email.cc(cc_addrs);
    }

    let bcc_addrs = parse_address_list(content.bcc);
    if !bcc_addrs.is_empty() {
        email.bcc(bcc_addrs);
    }

    if let Some(irt) = content.threading.in_reply_to.filter(|s| !s.is_empty()) {
        let ids: Vec<String> = irt.split_whitespace().map(String::from).collect();
        email.in_reply_to(ids);
    }
    if let Some(refs) = content.threading.references.filter(|s| !s.is_empty()) {
        let ids: Vec<String> = refs.split_whitespace().map(String::from).collect();
        email.references(ids);
    }

    debug!(
        "send_email: adding {} attachment(s) to JMAP request",
        content.attachments.len()
    );
    for att in &content.attachments {
        debug!(
            "send_email JMAP: blob_id={}, name={}, type={}",
            att.blob_id, att.name, att.content_type
        );
        email.attachment(build_attachment_body_part(att));
    }

    let response = request.send_set_email().await.map_err(email_set_error)?;
    let email_id = created_email_id(response)?;

    // Step 2: Submit via EmailSubmission/set with onSuccessUpdateEmail
    // to move the email from Drafts to Sent (and Inbox if self-addressed)
    trace!("Submitting email: id={email_id}");
    let mut request = client.build();
    let submit_req = request.set_email_submission();
    let mut rcpt_to = parse_recipient_emails(content.to);
    rcpt_to.extend(parse_recipient_emails(content.cc));
    rcpt_to.extend(parse_recipient_emails(content.bcc));

    submit_req
        .create()
        .email_id(&email_id)
        .identity_id(identity_id.as_str())
        .envelope(content.from_email, rcpt_to.iter().copied());

    // When sender is also a recipient, Stalwart's duplicate detection will
    // skip local SMTP delivery (same Message-ID already exists in account).
    // Add Inbox mailbox directly so the email appears in both Sent and Inbox.
    let self_addressed = rcpt_to
        .iter()
        .any(|r| r.eq_ignore_ascii_case(content.from_email));

    let on_success = submit_req
        .arguments()
        .on_success_update_email("c0")
        .mailbox_id(&drafts_id, false)
        .mailbox_id(&sent_id, true);

    if self_addressed {
        let inbox_id = mailboxes
            .iter()
            .find(|m| m.role == "inbox")
            .map(|m| m.id.as_str().to_string())
            .ok_or_else(|| {
                MissiveError::Jmap(JmapErrorKind::NoMailbox {
                    role: "inbox".to_string(),
                })
            })?;
        on_success.mailbox_id(&inbox_id, true);
    }
    // onSuccessUpdateEmail produces a second method response. The first
    // confirms submission. A failed filing must not prompt another send.
    let missing = || {
        MissiveError::Jmap(JmapErrorKind::Unknown {
            message: "Server did not confirm submission. Check Sent before retrying.".into(),
        })
    };
    let submission_error = |error: jmap_client::Error| match error {
        jmap_client::Error::Method(_) | jmap_client::Error::Set(_) => {
            MissiveError::Jmap(JmapErrorKind::SubmissionFailed {
                message: error.to_string(),
            })
        }
        // A lost or malformed response is not proof of a rejection.
        _ => missing(),
    };
    let response = request.send().await.map_err(submission_error)?;
    let mut methods = response.unwrap_method_responses().into_iter();
    let mut submission = methods
        .next()
        .ok_or_else(missing)?
        .unwrap_set_email_submission()
        .map_err(submission_error)?;
    let created = submission.created("c0").map_err(submission_error)?;
    if created.id().is_none_or(str::is_empty) {
        return Err(missing());
    }
    let filed = methods.next().is_some_and(|method| {
        method
            .unwrap_set_email()
            .and_then(|mut result| result.updated(&email_id))
            .is_ok()
    });
    Ok(if filed {
        SubmissionOutcome::Sent
    } else {
        SubmissionOutcome::SentButFilingUnconfirmed
    })
}

pub async fn mark_email_read(client: &Client, email_id: &EmailId) -> Result<(), MissiveError> {
    bulk_set_keyword(client, std::slice::from_ref(email_id), "$seen", true)
        .await?
        .require_all()
}

pub async fn mark_email_unread(client: &Client, email_id: &EmailId) -> Result<(), MissiveError> {
    bulk_set_keyword(client, std::slice::from_ref(email_id), "$seen", false)
        .await?
        .require_all()
}

pub async fn toggle_email_flagged(
    client: &Client,
    email_id: &EmailId,
    flagged: bool,
) -> Result<(), MissiveError> {
    bulk_set_keyword(client, std::slice::from_ref(email_id), "$flagged", flagged)
        .await?
        .require_all()
}

/// JMAP may accept some objects in a batch while rejecting others.
#[derive(Debug, Default)]
#[must_use]
pub struct MutationOutcome {
    pub confirmed: Vec<EmailId>,
    pub failed: Vec<(EmailId, MissiveError)>,
}

impl MutationOutcome {
    fn collect(ids: &[EmailId], mut check: impl FnMut(&str) -> jmap_client::Result<()>) -> Self {
        let mut outcome = Self::default();
        for id in ids {
            match check(id.as_str()) {
                Ok(()) => outcome.confirmed.push(id.clone()),
                Err(error) => outcome.failed.push((id.clone(), email_set_error(error))),
            }
        }
        outcome
    }

    fn updates(
        ids: &[EmailId],
        mut response: jmap_client::core::response::EmailSetResponse,
    ) -> Self {
        Self::collect(ids, |id| response.updated(id).map(|_| ()))
    }

    pub fn require_all(self) -> Result<(), MissiveError> {
        match self.failed.into_iter().next() {
            Some((_, error)) => Err(error),
            None => Ok(()),
        }
    }
}

fn email_set_error(error: jmap_client::Error) -> MissiveError {
    MissiveError::Jmap(JmapErrorKind::QueryFailed {
        method: "Email/set".to_owned(),
        message: error.to_string(),
    })
}

/// Check all selected messages before writing. A stale selection must never
/// turn a move to Trash into a permanent deletion.
async fn selection_state(
    client: &Client,
    ids: &[EmailId],
    source: &MailboxId,
) -> Result<String, MissiveError> {
    let limit = client
        .session()
        .core_capabilities()
        .map_or(500, |caps| caps.max_objects_in_get().clamp(1, 500));
    let mut state = None;
    for batch in ids.chunks(limit) {
        let mut read = client.build();
        read.get_email()
            .ids(batch.iter().map(EmailId::as_str))
            .properties([email::Property::Id, email::Property::MailboxIds]);
        let snapshot = read.send_get_email().await.map_err(|e| {
            MissiveError::Jmap(JmapErrorKind::QueryFailed {
                method: "Email/get".to_owned(),
                message: e.to_string(),
            })
        })?;
        let members: std::collections::HashSet<_> = snapshot
            .list()
            .iter()
            .filter(|message| message.mailbox_ids().contains(&source.as_str()))
            .filter_map(|message| message.id())
            .collect();
        if snapshot.state().is_empty()
            || state
                .as_deref()
                .is_some_and(|previous| previous != snapshot.state())
            || !snapshot.not_found().is_empty()
            || batch.iter().any(|id| !members.contains(id.as_str()))
        {
            return Err(selection_changed());
        }
        state = Some(snapshot.state().to_owned());
    }
    state.ok_or_else(selection_changed)
}

#[derive(Clone, Copy)]
enum MailChange<'a> {
    Destroy,
    Move(&'a MailboxId, &'a MailboxId),
    Keyword(&'a str, bool),
}

impl MailChange<'_> {
    async fn send(
        self,
        client: &Client,
        ids: &[EmailId],
        state: Option<&str>,
    ) -> Result<(MutationOutcome, String), MissiveError> {
        let mut request = client.build();
        let changes = request.set_email();
        if let Some(state) = state {
            if state.is_empty() {
                return Err(selection_changed());
            }
            changes.if_in_state(state);
        }
        match self {
            Self::Destroy => {
                changes.destroy(ids.iter().map(EmailId::as_str));
            }
            Self::Move(source, target) => {
                for id in ids {
                    changes
                        .update(id.as_str())
                        .mailbox_id(source.as_str(), false)
                        .mailbox_id(target.as_str(), true);
                }
            }
            Self::Keyword(keyword, value) => {
                for id in ids {
                    changes.update(id.as_str()).keyword(keyword, value);
                }
            }
        }
        let mut result = request.send_set_email().await.map_err(email_set_error)?;
        let next = result.take_new_state();
        let outcome = if matches!(self, Self::Destroy) {
            MutationOutcome::collect(ids, |id| result.destroyed(id))
        } else {
            MutationOutcome::updates(ids, result)
        };
        Ok((outcome, next))
    }

    async fn apply(
        self,
        client: &Client,
        ids: &[EmailId],
        mut state: Option<String>,
    ) -> Result<MutationOutcome, MissiveError> {
        let limit = client
            .session()
            .core_capabilities()
            .map_or(500, |caps| caps.max_objects_in_set().clamp(1, 500));
        let mut outcome = MutationOutcome::default();
        for batch in ids.chunks(limit) {
            match self.send(client, batch, state.as_deref()).await {
                Ok((part, next)) => {
                    // Chain conditional writes to the state returned by the last batch.
                    if state.is_some() {
                        state = Some(next);
                    }
                    outcome.confirmed.extend(part.confirmed);
                    outcome.failed.extend(part.failed);
                }
                Err(error) if outcome.confirmed.is_empty() => return Err(error),
                Err(error) => {
                    // Do not replay a partially executed request. Report the unconfirmed tail.
                    let completed = outcome.confirmed.len() + outcome.failed.len();
                    outcome.failed.extend(
                        ids[completed..]
                            .iter()
                            .cloned()
                            .map(|id| (id, error.clone())),
                    );
                    break;
                }
            }
        }
        Ok(outcome)
    }
}

pub async fn delete_emails(
    client: &Client,
    ids: &[EmailId],
    source: &MailboxId,
    trash: &MailboxId,
) -> Result<MutationOutcome, MissiveError> {
    let state = selection_state(client, ids, source).await?;
    let change = if source == trash {
        MailChange::Destroy
    } else {
        MailChange::Move(source, trash)
    };
    change.apply(client, ids, Some(state)).await
}

fn unique_role_id(mailboxes: &[MailboxInfo], role: &str) -> Result<MailboxId, MissiveError> {
    let mut matches = mailboxes.iter().filter(|m| m.role == role);
    let mailbox = matches.next().ok_or_else(|| {
        MissiveError::Jmap(JmapErrorKind::NoMailbox {
            role: role.to_string(),
        })
    })?;
    if mailbox.id.as_str().is_empty() || matches.next().is_some() {
        return Err(selection_changed());
    }
    Ok(mailbox.id.clone())
}

pub async fn find_mailbox_by_role(client: &Client, role: &str) -> Result<MailboxId, MissiveError> {
    unique_role_id(&fetch_mailboxes(client).await?, role)
}

/// Only the JMAP roles can authorize folder cleanup, never a display name.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CleanupRole {
    Junk,
    Trash,
}

#[derive(Debug, Serialize)]
pub struct CleanupPreview {
    role: CleanupRole,
    ids: Vec<EmailId>,
}

/// Resolve source and destination from one Mailbox/get response. A Junk
/// operation must never reach the permanent-deletion branch of delete_emails.
fn cleanup_target(
    mailboxes: &[MailboxInfo],
    source: &MailboxId,
) -> Result<(CleanupRole, MailboxId), MissiveError> {
    let trash = unique_role_id(mailboxes, "trash")?;
    let mut sources = mailboxes.iter().filter(|m| m.id == *source);
    let role = sources.next().map(|m| m.role.as_str());
    if sources.next().is_some() {
        return Err(selection_changed());
    }
    match role {
        Some("trash") if source == &trash => Ok((CleanupRole::Trash, trash)),
        Some("junk") if source != &trash && source == &unique_role_id(mailboxes, "junk")? => {
            Ok((CleanupRole::Junk, trash))
        }
        _ => Err(selection_changed()),
    }
}

/// Snapshot all messages in the role-checked folder without opening any.
pub async fn preview_cleanup(
    client: &Client,
    source: &MailboxId,
) -> Result<CleanupPreview, MissiveError> {
    let (role, _) = cleanup_target(&fetch_mailboxes(client).await?, source)?;
    let ids = fetch_matching_ids(client, build_email_filter(source, None)).await?;
    Ok(CleanupPreview { role, ids })
}

/// Apply only the IDs explicitly confirmed by the user. Re-querying the
/// folder here would silently include mail received after confirmation.
pub async fn empty_mailbox(
    client: &Client,
    ids: &[EmailId],
    source: &MailboxId,
    expected: CleanupRole,
) -> Result<MutationOutcome, MissiveError> {
    let (role, trash) = cleanup_target(&fetch_mailboxes(client).await?, source)?;
    if role != expected {
        return Err(selection_changed());
    }
    delete_emails(client, ids, source, &trash).await
}

/// Move the confirmed selection back to Inbox, rejecting stale mailbox membership.
pub async fn move_selection_to_inbox(
    client: &Client,
    ids: &[EmailId],
    source: &MailboxId,
) -> Result<MutationOutcome, MissiveError> {
    let inbox = find_mailbox_by_role(client, "inbox").await?;
    if source == &inbox {
        return Err(MissiveError::Jmap(JmapErrorKind::Unknown {
            message: "These messages are already in Inbox.".into(),
        }));
    }
    let state = selection_state(client, ids, source).await?;
    MailChange::Move(source, &inbox)
        .apply(client, ids, Some(state))
        .await
}

pub async fn move_email(
    client: &Client,
    email_id: &EmailId,
    from_mailbox_id: &MailboxId,
    to_mailbox_id: &MailboxId,
) -> Result<(), MissiveError> {
    bulk_move_emails(
        client,
        std::slice::from_ref(email_id),
        from_mailbox_id,
        to_mailbox_id,
    )
    .await?
    .require_all()
}

pub async fn bulk_move_emails(
    client: &Client,
    email_ids: &[EmailId],
    from_mailbox_id: &MailboxId,
    to_mailbox_id: &MailboxId,
) -> Result<MutationOutcome, MissiveError> {
    if from_mailbox_id == to_mailbox_id {
        return Err(MissiveError::Jmap(JmapErrorKind::Unknown {
            message: "Choose a different destination folder.".into(),
        }));
    }
    MailChange::Move(from_mailbox_id, to_mailbox_id)
        .apply(client, email_ids, None)
        .await
}

pub async fn bulk_set_keyword(
    client: &Client,
    email_ids: &[EmailId],
    keyword: &str,
    value: bool,
) -> Result<MutationOutcome, MissiveError> {
    MailChange::Keyword(keyword, value)
        .apply(client, email_ids, None)
        .await
}

fn format_timestamp(ts: i64, now: DateTime<Local>) -> String {
    use chrono::Utc;
    let dt: DateTime<Local> = DateTime::<Utc>::from_timestamp(ts, 0)
        .unwrap_or_default()
        .with_timezone(&Local);

    if dt.date_naive() == now.date_naive() {
        dt.format("%l:%M %p").to_string().trim().to_string()
    } else if now.signed_duration_since(dt).num_days() < 7 {
        dt.format("%a %l:%M %p").to_string().trim().to_string()
    } else if dt.format("%Y").to_string() == now.format("%Y").to_string() {
        dt.format("%b %e").to_string().trim().to_string()
    } else {
        dt.format("%b %e, %Y").to_string().trim().to_string()
    }
}

fn build_cid_map(email: &Email) -> HashMap<String, String> {
    let mut cid_map = HashMap::new();
    if let Some(attachments) = email.attachments() {
        for part in attachments {
            if let Some(cid) = part.content_id()
                && let Some(blob_id) = part.blob_id()
            {
                cid_map.insert(cid.to_string(), blob_id.to_string());
            }
        }
    }
    cid_map
}

fn extract_html_body(email: &Email, cid_map: &HashMap<String, String>) -> Option<String> {
    if let Some(html_parts) = email.html_body() {
        for part in html_parts {
            if let Some(part_id) = part.part_id()
                && let Some(body_value) = email.body_value(part_id)
            {
                let raw_html = body_value.value();
                if !raw_html.is_empty() {
                    return Some(sanitize_email_html(raw_html, cid_map));
                }
            }
        }
    }
    None
}

fn extract_text_body(email: &Email) -> String {
    if let Some(text_parts) = email.text_body() {
        for part in text_parts {
            if let Some(part_id) = part.part_id()
                && let Some(body_value) = email.body_value(part_id)
            {
                return body_value.value().to_string();
            }
        }
    }
    String::new()
}

fn format_addresses_raw(addresses: Option<&[EmailAddress]>) -> String {
    addresses
        .map(|addrs| {
            addrs
                .iter()
                .map(|a| a.email().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn format_addresses(addresses: Option<&[EmailAddress]>) -> String {
    addresses
        .map(|addrs| {
            addrs
                .iter()
                .map(|a| {
                    a.name()
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| a.email())
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn role_to_string(role: &Role) -> String {
    match role {
        Role::Inbox => "inbox".to_string(),
        Role::Sent => "sent".to_string(),
        Role::Drafts => "drafts".to_string(),
        Role::Trash => "trash".to_string(),
        Role::Junk => "junk".to_string(),
        Role::Archive => "archive".to_string(),
        Role::Important => "important".to_string(),
        Role::Other(s) => s.clone(),
        Role::None => String::new(),
    }
}

fn role_sort_priority(role: &str) -> u8 {
    match role {
        "inbox" => 0,
        "drafts" => 1,
        "sent" => 2,
        "archive" => 3,
        "junk" => 4,
        "trash" => 5,
        "" => 6,
        _ => 7,
    }
}

/// Extract custom (non-system) keywords from a JMAP keyword list.
/// Filters out any keyword starting with `$` and returns the rest sorted alphabetically.
pub fn extract_custom_keywords(keywords: &[&str]) -> Vec<String> {
    let mut custom: Vec<String> = keywords
        .iter()
        .filter(|k| !k.starts_with('$'))
        .map(|k| (*k).to_string())
        .collect();
    custom.sort();
    custom
}

/// Fetch the current JMAP Email state string.
///
/// Used as a baseline for `email_changes()` calls that detect new/updated/deleted emails.
pub async fn get_email_state(client: &Client) -> Result<String, MissiveError> {
    let mut request = client.build();
    let empty: Vec<&str> = Vec::new();
    request
        .get_email()
        .ids(empty)
        .properties([email::Property::Id]);
    let response = request.send_get_email().await.map_err(|e| {
        error!("JMAP Email/get state fetch error: {e}");
        MissiveError::Jmap(JmapErrorKind::QueryFailed {
            method: "Email/get".to_string(),
            message: e.to_string(),
        })
    })?;
    Ok(response.state().to_string())
}

#[cfg(test)]
pub(crate) mod mail_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use jmap_client::mailbox::Role;

    // --- format_timestamp tests ---

    fn local_time(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> Result<DateTime<Local>, &'static str> {
        Local
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
            .ok_or("invalid or ambiguous local time")
    }

    #[test]
    fn test_format_timestamp_today() -> Result<(), &'static str> {
        let now = local_time(2025, 6, 15, 18, 0)?;
        let ts = local_time(2025, 6, 15, 15, 30)?.timestamp();
        let result = format_timestamp(ts, now);
        // Should show time only (no date), e.g. "3:30 PM" or local equivalent
        assert!(
            result.contains(":30"),
            "Expected time format, got: {result}"
        );
        assert!(
            !result.contains("Jun"),
            "Should not contain month for today, got: {result}"
        );
        Ok(())
    }

    #[test]
    fn test_format_timestamp_this_week() -> Result<(), &'static str> {
        // "now" is Sunday Jun 15, timestamp is Wednesday Jun 11 (4 days ago)
        let now = local_time(2025, 6, 15, 18, 0)?;
        let dt_target = local_time(2025, 6, 11, 15, 30)?;
        let ts = dt_target.timestamp();
        let result = format_timestamp(ts, now);
        // Should show day + time like "Wed 3:30 PM"
        assert!(result.contains("Wed"), "Expected day name, got: {result}");
        Ok(())
    }

    #[test]
    fn test_format_timestamp_this_year() -> Result<(), &'static str> {
        // "now" is Jun 15, timestamp is Jan 15 (same year, >7 days ago)
        let now = local_time(2025, 6, 15, 18, 0)?;
        let dt_target = local_time(2025, 1, 15, 15, 30)?;
        let ts = dt_target.timestamp();
        let result = format_timestamp(ts, now);
        assert!(
            result.contains("Jan") && result.contains("15"),
            "Expected 'Jan 15', got: {result}"
        );
        assert!(
            !result.contains("2025"),
            "Should not contain year for same year, got: {result}"
        );
        Ok(())
    }

    #[test]
    fn test_format_timestamp_older_year() -> Result<(), &'static str> {
        let now = local_time(2025, 6, 15, 18, 0)?;
        let dt_target = local_time(2023, 1, 15, 15, 30)?;
        let ts = dt_target.timestamp();
        let result = format_timestamp(ts, now);
        assert!(
            result.contains("Jan") && result.contains("15") && result.contains("2023"),
            "Expected 'Jan 15, 2023', got: {result}"
        );
        Ok(())
    }

    // --- format_file_size tests ---

    #[test]
    fn test_format_file_size_bytes() {
        assert_eq!(format_file_size(500), "500 B");
    }

    #[test]
    fn test_format_file_size_kb() {
        let result = format_file_size(2048);
        assert_eq!(result, "2.0 KB");
    }

    #[test]
    fn test_format_file_size_mb() {
        let result = format_file_size(2 * 1024 * 1024);
        assert_eq!(result, "2.0 MB");
    }

    // --- format_addresses tests ---

    #[test]
    fn test_format_addresses_none() {
        assert_eq!(format_addresses(None), "");
    }

    #[test]
    fn test_format_addresses_with_name() -> serde_json::Result<()> {
        let addrs: Vec<EmailAddress> = serde_json::from_value(serde_json::json!([
            {"name": "Alice", "email": "alice@example.com"}
        ]))?;
        assert_eq!(format_addresses(Some(&addrs)), "Alice");
        Ok(())
    }

    #[test]
    fn test_format_addresses_without_name() -> serde_json::Result<()> {
        let addrs: Vec<EmailAddress> = serde_json::from_value(serde_json::json!([
            {"name": null, "email": "bob@example.com"}
        ]))?;
        assert_eq!(format_addresses(Some(&addrs)), "bob@example.com");
        Ok(())
    }

    #[test]
    fn test_format_addresses_multiple() -> serde_json::Result<()> {
        let addrs: Vec<EmailAddress> = serde_json::from_value(serde_json::json!([
            {"name": "Alice", "email": "alice@example.com"},
            {"name": null, "email": "bob@example.com"}
        ]))?;
        assert_eq!(format_addresses(Some(&addrs)), "Alice, bob@example.com");
        Ok(())
    }

    // --- role_to_string tests ---

    #[test]
    fn test_role_to_string_known() {
        assert_eq!(role_to_string(&Role::Inbox), "inbox");
        assert_eq!(role_to_string(&Role::Sent), "sent");
        assert_eq!(role_to_string(&Role::Drafts), "drafts");
        assert_eq!(role_to_string(&Role::Trash), "trash");
        assert_eq!(role_to_string(&Role::Junk), "junk");
        assert_eq!(role_to_string(&Role::Archive), "archive");
        assert_eq!(role_to_string(&Role::Important), "important");
    }

    #[test]
    fn test_role_to_string_other() {
        assert_eq!(role_to_string(&Role::Other("custom".into())), "custom");
    }

    #[test]
    fn test_role_to_string_none() {
        assert_eq!(role_to_string(&Role::None), "");
    }

    // --- typed ID tests ---

    #[test]
    fn typed_id_from_str() {
        let id = MailboxId::from("abc");
        assert_eq!(id.as_str(), "abc");
    }

    #[test]
    fn typed_id_from_string() {
        let id = EmailId::from("123".to_string());
        assert_eq!(id.as_str(), "123");
    }

    #[test]
    fn typed_id_display() {
        let id = BlobId::from("blob-xyz");
        assert_eq!(format!("{id}"), "blob-xyz");
    }

    #[test]
    fn typed_id_serde_roundtrip() -> serde_json::Result<()> {
        let id = MailboxId::from("test-id");
        let json = serde_json::to_string(&id)?;
        assert_eq!(json, "\"test-id\"");
        let deserialized: MailboxId = serde_json::from_str(&json)?;
        assert_eq!(deserialized, id);
        Ok(())
    }

    // --- JmapUrl tests ---

    #[test]
    fn jmap_url_host_with_scheme() {
        let url = JmapUrl::from("https://mail.example.com/jmap");
        assert_eq!(url.host(), "mail.example.com");
    }

    #[test]
    fn jmap_url_host_without_scheme() {
        let url = JmapUrl::from("mail.example.com");
        assert_eq!(url.host(), "mail.example.com");
    }

    #[test]
    fn jmap_url_host_with_port() {
        let url = JmapUrl::from("https://mail.example.com:443/jmap");
        assert_eq!(url.host(), "mail.example.com:443");
    }

    #[test]
    fn jmap_url_display() {
        let url = JmapUrl::from("https://mail.example.com");
        assert_eq!(format!("{url}"), "https://mail.example.com");
    }

    #[test]
    fn jmap_url_is_empty() {
        assert!(JmapUrl::default().is_empty());
        assert!(!JmapUrl::from("https://example.com").is_empty());
    }

    // --- role_sort_priority tests ---

    // --- parse_address_list tests ---

    #[test]
    fn parse_address_list_single() {
        let result = parse_address_list("alice@example.com");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].email(), "alice@example.com");
    }

    #[test]
    fn parse_address_list_multiple() {
        let result = parse_address_list("alice@example.com, bob@example.com");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].email(), "alice@example.com");
        assert_eq!(result[1].email(), "bob@example.com");
    }

    #[test]
    fn parse_address_list_trailing_leading_commas() {
        let result = parse_address_list(",alice@example.com,");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].email(), "alice@example.com");
    }

    #[test]
    fn parse_address_list_whitespace_trimmed() {
        let result = parse_address_list("  alice@example.com  ,  bob@example.com  ");
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].email(), "alice@example.com");
        assert_eq!(result[1].email(), "bob@example.com");
    }

    #[test]
    fn parse_address_list_empty() {
        let result = parse_address_list("");
        assert!(result.is_empty());
    }

    // --- parse_recipient_emails tests ---

    #[test]
    fn parse_recipient_emails_to_only() {
        let result = parse_recipient_emails("alice@example.com, bob@example.com");
        assert_eq!(result, vec!["alice@example.com", "bob@example.com"]);
    }

    #[test]
    fn parse_recipient_emails_empty_cc() {
        let mut rcpt_to = parse_recipient_emails("alice@example.com");
        rcpt_to.extend(parse_recipient_emails(""));
        assert_eq!(rcpt_to, vec!["alice@example.com"]);
    }

    #[test]
    fn parse_recipient_emails_to_and_cc() {
        let mut rcpt_to = parse_recipient_emails("alice@example.com");
        rcpt_to.extend(parse_recipient_emails("bob@example.com, carol@example.com"));
        assert_eq!(
            rcpt_to,
            vec!["alice@example.com", "bob@example.com", "carol@example.com"]
        );
    }

    #[test]
    fn parse_recipient_emails_self_delivery() {
        let sender = "alice@example.com";
        let mut rcpt_to = parse_recipient_emails(sender);
        rcpt_to.extend(parse_recipient_emails(""));
        assert_eq!(rcpt_to, vec!["alice@example.com"]);
        assert!(rcpt_to.contains(&sender));
    }

    #[test]
    fn parse_recipient_emails_dedup_across_to_and_cc() {
        let mut rcpt_to = parse_recipient_emails("alice@example.com, bob@example.com");
        rcpt_to.extend(parse_recipient_emails("bob@example.com, carol@example.com"));
        rcpt_to.sort_unstable();
        rcpt_to.dedup();
        assert_eq!(
            rcpt_to,
            vec!["alice@example.com", "bob@example.com", "carol@example.com"]
        );
    }

    #[test]
    fn test_role_sort_priority() {
        assert_eq!(role_sort_priority("inbox"), 0);
        assert_eq!(role_sort_priority("drafts"), 1);
        assert_eq!(role_sort_priority("sent"), 2);
        assert_eq!(role_sort_priority("archive"), 3);
        assert_eq!(role_sort_priority("junk"), 4);
        assert_eq!(role_sort_priority("trash"), 5);
        assert_eq!(role_sort_priority(""), 6);
        assert_eq!(role_sort_priority("other"), 7);
    }

    // --- JmapUrl validation tests ---

    #[test]
    fn jmap_url_parse_valid() -> Result<(), JmapUrlError> {
        let url = JmapUrl::parse("https://mail.example.com/jmap")?;
        assert_eq!(url.as_str(), "https://mail.example.com/jmap");
        Ok(())
    }

    #[test]
    fn jmap_url_parse_empty_allowed() -> Result<(), JmapUrlError> {
        let url = JmapUrl::parse("")?;
        assert!(url.is_empty());
        Ok(())
    }

    #[test]
    fn jmap_url_parse_missing_scheme() -> Result<(), &'static str> {
        let err = JmapUrl::parse("mail.example.com")
            .err()
            .ok_or("expected invalid URL")?;
        assert_eq!(
            err.to_string(),
            "invalid JMAP URL: URL must include a scheme (e.g., https://)"
        );
        Ok(())
    }

    #[test]
    fn jmap_url_parse_missing_host() -> Result<(), &'static str> {
        let err = JmapUrl::parse("https://")
            .err()
            .ok_or("expected invalid URL")?;
        assert_eq!(err.to_string(), "invalid JMAP URL: URL must include a host");
        Ok(())
    }

    #[test]
    fn jmap_url_from_str_valid() -> Result<(), JmapUrlError> {
        let url: JmapUrl = "https://mail.example.com/jmap".parse()?;
        assert_eq!(url.as_str(), "https://mail.example.com/jmap");
        Ok(())
    }

    #[test]
    fn jmap_url_from_str_invalid() {
        let result: Result<JmapUrl, _> = "mail.example.com".parse();
        assert!(result.is_err());
    }

    #[test]
    fn jmap_url_validate_valid() {
        let url = JmapUrl::from("https://mail.example.com/jmap");
        assert!(url.validate().is_ok());
    }

    #[test]
    fn jmap_url_validate_empty() {
        let url = JmapUrl::default();
        assert!(url.validate().is_ok());
    }

    #[test]
    fn jmap_url_validate_invalid() {
        let url = JmapUrl::from("mail.example.com");
        assert!(url.validate().is_err());
    }

    // --- SearchQuery tests ---

    #[test]
    fn search_query_empty_returns_none() {
        assert!(SearchQuery::new("").is_none());
    }

    #[test]
    fn search_query_whitespace_returns_none() {
        assert!(SearchQuery::new("  ").is_none());
    }

    #[test]
    fn search_query_valid_returns_some() -> Result<(), &'static str> {
        let q = SearchQuery::new("hello").ok_or("missing query")?;
        assert_eq!(q.as_ref(), "hello");
        Ok(())
    }

    #[test]
    fn search_query_trims_whitespace() -> Result<(), &'static str> {
        let q = SearchQuery::new(" hello world ").ok_or("missing query")?;
        assert_eq!(q.as_ref(), "hello world");
        Ok(())
    }

    #[test]
    fn search_query_display() -> Result<(), &'static str> {
        let q = SearchQuery::new("test").ok_or("missing query")?;
        assert_eq!(format!("{q}"), "test");
        Ok(())
    }

    // --- build_email_filter tests ---

    #[test]
    fn build_filter_without_search() -> serde_json::Result<()> {
        let mailbox_id = MailboxId::from("inbox-1");
        let filter = build_email_filter(&mailbox_id, None);
        // Without search, should be a simple condition (not an operator)
        let json = serde_json::to_string(&filter)?;
        assert!(json.contains("inMailbox"));
        assert!(!json.contains("text"));
        Ok(())
    }

    #[test]
    fn build_filter_with_search() -> serde_json::Result<()> {
        let mailbox_id = MailboxId::from("inbox-1");
        let query = SearchQuery::new("hello");
        assert!(query.is_some());
        let filter = build_email_filter(&mailbox_id, query.as_ref());
        let json = serde_json::to_string(&filter)?;
        assert!(json.contains("inMailbox"));
        assert!(json.contains("\"text\""));
        assert!(json.contains("hello"));
        assert!(json.contains("AND"));
        Ok(())
    }

    // --- extract_custom_keywords tests ---

    #[test]
    fn extract_custom_keywords_filters_system_keywords() {
        let keywords = vec!["$seen", "$flagged", "work", "$draft", "personal"];
        let result = extract_custom_keywords(&keywords);
        assert_eq!(result, vec!["personal", "work"]);
    }

    #[test]
    fn extract_custom_keywords_empty_when_all_system() {
        let keywords = vec!["$seen", "$flagged", "$draft"];
        let result = extract_custom_keywords(&keywords);
        assert!(result.is_empty());
    }

    #[test]
    fn extract_custom_keywords_empty_input() {
        let keywords: Vec<&str> = vec![];
        let result = extract_custom_keywords(&keywords);
        assert!(result.is_empty());
    }

    #[test]
    fn extract_custom_keywords_sorted_alphabetically() {
        let keywords = vec!["zebra", "alpha", "$seen", "middle"];
        let result = extract_custom_keywords(&keywords);
        assert_eq!(result, vec!["alpha", "middle", "zebra"]);
    }
}
