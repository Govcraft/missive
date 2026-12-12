//! Synthetic loopback JMAP responses exercise request bodies and HTTP 200 failures.
use super::*;
use axum::{
    Json, Router,
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn mock_server(
    responses: Vec<Value>,
) -> TestResult<(Client, mpsc::UnboundedReceiver<Value>)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let session = json!({
        "capabilities": {}, "accounts": {}, "primaryAccounts": {"urn:ietf:params:jmap:mail":"a"},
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
        let result = delete_emails(&client, &[EmailId::from("first")], &trash, &trash).await;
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
    .await?;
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
