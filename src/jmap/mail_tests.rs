//! Synthetic loopback JMAP responses exercise request bodies and HTTP 200 failures.
use super::*;
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) async fn mock_server(
    responses: Vec<Value>,
) -> TestResult<(Client, mpsc::UnboundedReceiver<Value>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let session = json!({
        "capabilities": {"urn:ietf:params:jmap:core":{
            "maxSizeUpload":10485760,"maxConcurrentUpload":4,
            "maxSizeRequest":10485760,"maxConcurrentRequests":4,
            "maxCallsInRequest":16,"maxObjectsInGet":3,"maxObjectsInSet":4,
            "collationAlgorithms":[]
        }}, "accounts": {}, "primaryAccounts": {"urn:ietf:params:jmap:mail":"a"},
        "username": "test", "state":"session", "apiUrl":format!("{base}/jmap"),
        "downloadUrl":format!("{base}/download"), "uploadUrl":format!("{base}/upload"),
        "eventSourceUrl":format!("{base}/events")
    });
    let (tx, rx) = mpsc::unbounded_channel();
    let replies = Arc::new(Mutex::new(responses.into_iter()));
    let app = Router::new()
        .route("/.well-known/jmap", get(move || async { Json(session) }))
        .route(
            "/jmap",
            post(move |Json(request): Json<Value>| {
                let replies = replies.clone();
                let _ = tx.send(request["methodCalls"][0].clone());
                async move {
                    let calls = replies.lock().await.next().unwrap_or_default();
                    Json(json!({"methodResponses":calls,"sessionState":"session"}))
                }
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let client = Client::new()
        .credentials(("test", "fixture"))
        .connect(&base)
        .await?;
    Ok((client, rx))
}

fn membership(list: Value) -> Value {
    json!([["Email/get",{"state":"original", "list":list,"notFound":[]}, "s0"]])
}

#[tokio::test]
async fn stale_or_mixed_selection_never_issues_destroy() -> TestResult {
    let trash = MailboxId::from("trash");
    let wrong = json!({"id":"first","mailboxIds":{"inbox":true}});
    let valid = json!({"id":"second","mailboxIds":{"trash":true}});
    for (ids, list) in [
        (vec!["first"], json!([wrong])),
        (vec!["first", "second"], json!([wrong, valid])),
        (vec!["first", "second"], json!([valid])),
    ] {
        let (client, mut calls) = mock_server(vec![membership(list)]).await?;
        let ids: Vec<_> = ids.into_iter().map(EmailId::from).collect();
        assert!(delete_emails(&client, &ids, &trash, &trash).await.is_err());
        let read = calls.try_recv()?;
        assert_eq!(read[0], "Email/get");
        assert_eq!(read[1]["ids"], json!(ids));
        assert!(calls.try_recv().is_err());
    }
    Ok(())
}

#[tokio::test]
async fn trash_destroy_is_conditional_and_never_retries_a_state_mismatch() -> TestResult {
    let trash = MailboxId::from("trash");
    for (reply, success) in [
        (json!([["error",{"type":"stateMismatch"},"s0"]]), false),
        (json!([["Email/set",{"destroyed":["first"]},"s0"]]), true),
    ] {
        let (client, mut calls) = mock_server(vec![
            membership(json!([{"id":"first","mailboxIds":{"trash":true}}])),
            reply,
        ])
        .await?;
        let result = delete_emails(&client, &[EmailId::from("first")], &trash, &trash)
            .await
            .and_then(MutationOutcome::require_all);
        assert_eq!(result.is_ok(), success, "{result:?}");
        assert_eq!(calls.try_recv()?[0], "Email/get");
        let write = calls.try_recv()?;
        assert_eq!(write[0], "Email/set");
        assert_eq!(write[1]["ifInState"], "original");
        assert_eq!(write[1]["destroy"], json!(["first"]));
        assert!(calls.try_recv().is_err());
    }
    Ok(())
}

#[tokio::test]
async fn inbox_delete_only_moves_messages_to_trash() -> TestResult {
    let (client, mut calls) = mock_server(vec![
        membership(json!([{"id":"first","mailboxIds":{"inbox":true}}])),
        json!([["Email/set",{"updated":{"first":null}},"s0"]]),
    ])
    .await?;
    delete_emails(
        &client,
        &[EmailId::from("first")],
        &MailboxId::from("inbox"),
        &MailboxId::from("trash"),
    )
    .await?
    .require_all()?;
    assert_eq!(calls.try_recv()?[0], "Email/get");
    let write = calls.try_recv()?;
    assert_eq!(write[1]["ifInState"], "original");
    assert!(write[1].get("destroy").is_none());
    assert_eq!(
        write[1]["update"]["first"],
        json!({"mailboxIds/inbox":false,"mailboxIds/trash":true})
    );
    Ok(())
}

pub(crate) fn mailboxes() -> Value {
    json!([["Mailbox/get",{"state":"s","list":[
        {"id":"drafts","name":"Drafts","role":"drafts","unreadEmails":0},
        {"id":"sent","name":"Sent","role":"sent","unreadEmails":0}
    ],"notFound":[]},"s0"]])
}

fn message() -> EmailContent<'static> {
    EmailContent {
        from_email: "a@example.org",
        to: "b@example.org",
        cc: "",
        bcc: "",
        subject: "test",
        body_text: "content",
        body_html: None,
        threading: &ThreadingHeaders {
            in_reply_to: None,
            references: None,
        },
        attachments: vec![],
    }
}

pub(crate) fn email_created() -> Value {
    json!([["Email/set",{"created":{"c0":{"id":"first"}}},"s0"]])
}

#[tokio::test]
async fn draft_requires_successful_creation_with_an_id() -> TestResult {
    for (reply, success) in [
        (json!([["error",{"type":"forbidden"},"s0"]]), false),
        (
            json!([["Email/set",{"notCreated":{"c0":{"type":"overQuota"}}},"s0"]]),
            false,
        ),
        (json!([["Email/set",{"created":{"c0":{}}},"s0"]]), false),
        (
            json!([["Email/set",{"created":{"other":{"id":"first"}}},"s0"]]),
            false,
        ),
        (email_created(), true),
    ] {
        let (client, mut calls) = mock_server(vec![mailboxes(), reply]).await?;
        let result = save_draft(&client, &message()).await;
        assert_eq!(result.is_ok(), success, "{result:?}");
        assert_eq!(calls.try_recv()?[0], "Mailbox/get");
        assert_eq!(calls.try_recv()?[0], "Email/set");
    }
    Ok(())
}

#[tokio::test]
async fn submission_requires_successful_creation_and_distinguishes_filing_failure() -> TestResult {
    let submitted = json!(["EmailSubmission/set",{"created":{"c0":{"id":"sub"}}},"s0"]);
    let unfiled = || Some(SubmissionOutcome::SentButFilingUnconfirmed);
    for (reply, expected) in [
        (json!([["error",{"type":"forbidden"},"s0"]]), None),
        (
            json!([["EmailSubmission/set",{"notCreated":{"c0":{"type":"forbidden"}}},"s0"]]),
            None,
        ),
        (json!([["EmailSubmission/set",{"created":{}},"s0"]]), None),
        (json!([submitted]), unfiled()),
        (
            json!([submitted,["error",{"type":"stateMismatch"},"s0"]]),
            unfiled(),
        ),
        (
            json!([submitted,["Email/set",{"notUpdated":{"first":{"type":"forbidden"}}},"s0"]]),
            unfiled(),
        ),
        (
            json!([submitted,["Email/set",{"updated":{"other":null}},"s0"]]),
            unfiled(),
        ),
        (
            json!([submitted,["Email/set",{"updated":{"first":null}},"s0"]]),
            Some(SubmissionOutcome::Sent),
        ),
    ] {
        let (client, mut calls) = mock_server(vec![mailboxes(), email_created(), reply]).await?;
        let result = send_email(&client, &IdentityId::from("id"), &message()).await;
        assert_eq!(result.as_ref().ok(), expected.as_ref(), "{result:?}");
        assert_eq!(calls.try_recv()?[0], "Mailbox/get");
        assert_eq!(calls.try_recv()?[0], "Email/set");
        assert_eq!(calls.try_recv()?[0], "EmailSubmission/set");
        assert!(calls.try_recv().is_err());
    }
    Ok(())
}

#[tokio::test]
async fn partial_changes_report_rejected_and_missing_ids() -> TestResult {
    let ids = ["first", "second", "third"].map(EmailId::from);
    let update = json!([["Email/set",{"updated":{"first":null},"notUpdated":{"second":{"type":"forbidden"}}},"s0"]]);
    let trash = MailboxId::from("trash");
    let (client, _calls) = mock_server(vec![
        update.clone(),update,
        membership(json!(ids.iter().map(|id|json!({"id":id,"mailboxIds":{"trash":true}})).collect::<Vec<_>>())),
        json!([["Email/set",{"destroyed":["first"],"notDestroyed":{"second":{"type":"forbidden"}}},"s0"]]),
    ]).await?;
    for outcome in [
        bulk_set_keyword(&client, &ids, "$seen", true).await?,
        bulk_move_emails(&client, &ids, &MailboxId::from("inbox"), &trash).await?,
        delete_emails(&client, &ids, &trash, &trash).await?,
    ] {
        assert_eq!(outcome.confirmed, &ids[..1]);
        let failures = outcome
            .failed
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(failures, ["second", "third"]);
        assert!(outcome.require_all().is_err());
    }
    Ok(())
}

fn query_page(position: usize, state: &str, ids: &[&str], total: Option<usize>) -> Value {
    json!([["Email/query", {
        "accountId":"a", "queryState":state, "position":position,
        "ids":ids, "total":total
    }, "s0"]])
}

#[tokio::test]
async fn unread_selection_queries_every_matching_id_without_fetching_bodies() -> TestResult {
    let (client, mut calls) = mock_server(vec![
        query_page(0, "same", &["first", "second"], Some(3)),
        query_page(2, "same", &["third"], Some(3)),
    ])
    .await?;
    let ids = fetch_unread_ids(
        &client,
        &MailboxId::from("work"),
        SearchQuery::new("  report  ").as_ref(),
    )
    .await?;
    assert_eq!(ids, ["first", "second", "third"].map(EmailId::from));
    for position in [0, 2] {
        let call = calls.try_recv()?;
        assert_eq!(call[0], "Email/query");
        assert_eq!(call[1]["position"], position);
        assert_eq!(
            call[1]["filter"],
            json!({"operator":"AND","conditions":[
                {"operator":"AND","conditions":[{"inMailbox":"work"},{"text":"report"}]},
                {"notKeyword":"$seen"}
            ]})
        );
    }
    assert!(calls.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn unread_selection_accepts_empty_results_and_servers_without_totals() -> TestResult {
    let (client, mut calls) = mock_server(vec![
        query_page(0, "one", &[], Some(0)),
        query_page(0, "two", &["first"], None),
        query_page(1, "two", &[], None),
    ])
    .await?;
    let inbox = MailboxId::from("inbox");
    assert!(fetch_unread_ids(&client, &inbox, None).await?.is_empty());
    assert_eq!(
        calls.try_recv()?[1]["filter"],
        json!({"operator":"AND","conditions":[
            {"inMailbox":"inbox"}, {"notKeyword":"$seen"}
        ]})
    );
    assert_eq!(
        fetch_unread_ids(&client, &inbox, None).await?,
        [EmailId::from("first")]
    );
    Ok(())
}

#[tokio::test]
async fn unread_selection_rejects_stale_or_incomplete_pages() -> TestResult {
    for last in [
        query_page(1, "changed", &["second"], Some(2)),
        query_page(1, "same", &["first"], Some(2)),
        query_page(1, "same", &[], Some(2)),
        query_page(0, "same", &["second"], Some(2)),
        query_page(1, "same", &["second"], Some(3)),
        json!([["error",{"type":"serverFail"},"s0"]]),
    ] {
        let (client, _) =
            mock_server(vec![query_page(0, "same", &["first"], Some(2)), last]).await?;
        assert!(
            fetch_unread_ids(&client, &MailboxId::from("work"), None)
                .await
                .is_err()
        );
    }
    Ok(())
}

fn trash_members(ids: &[&str]) -> Value {
    membership(json!(
        ids.iter()
            .map(|id| json!({"id":id,"mailboxIds":{"trash":true}}))
            .collect::<Vec<_>>()
    ))
}

#[tokio::test]
async fn large_delete_checks_the_whole_selection_then_chains_conditional_batches() -> TestResult {
    let ids = ["a", "b", "c", "d", "e"].map(EmailId::from);
    let trash = MailboxId::from("trash");
    let (client, mut calls) = mock_server(vec![
        trash_members(&["a", "b", "c"]),
        trash_members(&["d", "e"]),
        json!([["Email/set",{"destroyed":["a","b","c","d"],"newState":"next"},"s0"]]),
        json!([["error",{"type":"stateMismatch"},"s0"]]),
    ])
    .await?;
    let result = delete_emails(&client, &ids, &trash, &trash).await?;
    assert_eq!(result.confirmed, ids[..4]);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].0, ids[4]);
    assert_eq!(calls.try_recv()?[1]["ids"], json!(&ids[..3]));
    assert_eq!(calls.try_recv()?[1]["ids"], json!(&ids[3..]));
    for (batch, state) in [(&ids[..4], "original"), (&ids[4..], "next")] {
        let call = calls.try_recv()?;
        assert_eq!(call[1]["ifInState"], state);
        assert_eq!(call[1]["destroy"], json!(batch));
    }
    assert!(calls.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn large_delete_aborts_without_writes_if_the_last_batch_has_changed() -> TestResult {
    let ids = ["a", "b", "c", "d"].map(EmailId::from);
    let trash = MailboxId::from("trash");
    let mut changed = trash_members(&["d"]);
    changed[0][1]["state"] = json!("newer");
    let (client, mut calls) = mock_server(vec![trash_members(&["a", "b", "c"]), changed]).await?;
    assert!(delete_emails(&client, &ids, &trash, &trash).await.is_err());
    assert_eq!(calls.try_recv()?[0], "Email/get");
    assert_eq!(calls.try_recv()?[0], "Email/get");
    assert!(calls.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn mark_read_honors_the_servers_set_limit_without_replaying_ids() -> TestResult {
    let ids = ["a", "b", "c", "d", "e"].map(EmailId::from);
    let (client, mut calls) = mock_server(vec![
        json!([["Email/set",{"updated":{"a":null,"b":null,"c":null,"d":null}},"s0"]]),
        json!([["Email/set",{"updated":{"e":null}},"s0"]]),
    ])
    .await?;
    let result = bulk_set_keyword(&client, &ids, "$seen", true).await?;
    assert_eq!(result.confirmed, ids);
    for batch in [&ids[..4], &ids[4..]] {
        let call = calls.try_recv()?;
        let updates = call[1]["update"].as_object().ok_or("missing updates")?;
        assert_eq!(updates.len(), batch.len());
        for id in batch {
            assert_eq!(updates[id.as_str()], json!({"keywords/$seen":true}));
        }
    }
    assert!(calls.try_recv().is_err());
    Ok(())
}

pub(crate) fn folders() -> Value {
    json!([["Mailbox/get",{"state":"s","list":[
        {"id":"i","name":"Inbox","role":"inbox"},
        {"id":"j","name":"Spam","role":"junk"},
        {"id":"t","name":"Deleted","role":"trash"},
        {"id":"a","name":"Archive","role":"archive"},
        {"id":"custom","name":"Trash"}
    ],"notFound":[]},"s0"]])
}

#[tokio::test]
async fn cleanup_preview_pages_the_entire_mailbox_with_no_keyword_or_text_filter() -> TestResult {
    for (source, role) in [("j", "junk"), ("t", "trash")] {
        let (client, mut calls) = mock_server(vec![
            folders(),
            query_page(0, "s", &["read"], Some(2)),
            query_page(1, "s", &["unread"], Some(2)),
        ])
        .await?;
        let preview = preview_cleanup(&client, &MailboxId::from(source)).await?;
        assert_eq!(
            serde_json::to_value(preview)?,
            json!({"role":role,"ids":["read","unread"]})
        );
        assert_eq!(calls.try_recv()?[0], "Mailbox/get");
        for position in [0, 1] {
            let call = calls.try_recv()?;
            assert_eq!(call[0], "Email/query");
            assert_eq!(call[1]["filter"], json!({"inMailbox":source}));
            assert_eq!(call[1]["position"], position);
        }
        assert!(calls.try_recv().is_err());
    }
    Ok(())
}

#[tokio::test]
async fn cleanup_rejects_wrong_roles_and_ambiguous_trash_before_touching_mail() -> TestResult {
    let mut ambiguous = folders();
    ambiguous[0][1]["list"][2]["id"] = json!("j");
    let mut duplicate = folders();
    duplicate[0][1]["list"][4]["role"] = json!("trash");
    let mut missing = folders();
    missing[0][1]["list"][2]["role"] = json!("sent");
    for (response, source, expected) in [
        (folders(), "custom", CleanupRole::Trash),
        (folders(), "i", CleanupRole::Junk),
        (folders(), "j", CleanupRole::Trash),
        (folders(), "t", CleanupRole::Junk),
        (ambiguous, "j", CleanupRole::Junk),
        (duplicate, "t", CleanupRole::Trash),
        (missing, "j", CleanupRole::Junk),
    ] {
        let (client, mut calls) = mock_server(vec![response]).await?;
        let result = empty_mailbox(
            &client,
            &[EmailId::from("one")],
            &MailboxId::from(source),
            expected,
        )
        .await;
        assert!(result.is_err());
        assert_eq!(calls.try_recv()?[0], "Mailbox/get");
        assert!(calls.try_recv().is_err());
    }
    let (client, mut calls) = mock_server(vec![folders()]).await?;
    assert!(
        preview_cleanup(&client, &MailboxId::from("custom"))
            .await
            .is_err()
    );
    assert_eq!(calls.try_recv()?[0], "Mailbox/get");
    assert!(calls.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn cleanup_rechecks_membership_and_never_reselects_new_arrivals() -> TestResult {
    for (source, role, reply) in [
        (
            "j",
            CleanupRole::Junk,
            json!([["Email/set",{"updated":{"confirmed":null}},"s0"]]),
        ),
        (
            "t",
            CleanupRole::Trash,
            json!([["Email/set",{"destroyed":["confirmed"]},"s0"]]),
        ),
    ] {
        let (client, mut calls) = mock_server(vec![
            folders(),
            membership(json!([{"id":"confirmed","mailboxIds":{(source):true}}])),
            reply,
        ])
        .await?;
        let ids = [EmailId::from("confirmed")];
        empty_mailbox(&client, &ids, &MailboxId::from(source), role)
            .await?
            .require_all()?;
        assert_eq!(calls.try_recv()?[0], "Mailbox/get");
        let get = calls.try_recv()?;
        assert_eq!(get[0], "Email/get");
        assert_eq!(get[1]["ids"], json!(ids));
        let set = calls.try_recv()?;
        assert_eq!(set[0], "Email/set");
        assert_eq!(set[1]["ifInState"], "original");
        if source == "j" {
            assert_eq!(
                set[1]["update"],
                json!({"confirmed":{"mailboxIds/j":false,"mailboxIds/t":true}})
            );
            assert!(set[1].get("destroy").is_none());
        } else {
            assert_eq!(set[1]["destroy"], json!(ids));
        }
        assert!(calls.try_recv().is_err());
    }
    let (client, mut calls) = mock_server(vec![
        folders(),
        membership(json!([{"id":"rescued","mailboxIds":{"i":true}}])),
    ])
    .await?;
    let stale = empty_mailbox(
        &client,
        &[EmailId::from("rescued")],
        &MailboxId::from("t"),
        CleanupRole::Trash,
    )
    .await;
    assert!(stale.is_err());
    assert_eq!(calls.try_recv()?[0], "Mailbox/get");
    assert_eq!(calls.try_recv()?[0], "Email/get");
    assert!(calls.try_recv().is_err());
    Ok(())
}
