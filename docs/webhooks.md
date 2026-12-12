# Receive mailbox events

The optional webhook worker watches one JMAP account and sends JSON by HTTP POST. Enable it only for a receiver you trust with mailbox data. **Even with `include_body = false`, a delivery can contain the subject, addresses and a message preview.**

## Configure the worker

Add these tables to your [server configuration](deployment.md). Set `url` to the final HTTPS endpoint. Missive does not follow redirects.

```toml
[background_worker]
enabled = true

[webhook]
url = "https://receiver.example.com/mail"
include_body = false
ping_interval = 60
state_dir = ".missive-webhooks"
```

Supply the following variables to the Missive process through a secret manager or a protected environment file. With the supplied systemd unit, use `/opt/missive/.env`. With Compose, explicitly pass the variables to the service and mount the configuration and a persistent state directory.

| Variable | Purpose |
| --- | --- |
| `ACTON_WEBHOOK__JMAP_USERNAME` | Account to monitor |
| `ACTON_WEBHOOK__JMAP_PASSWORD` | Password for that account |
| `ACTON_WEBHOOK__SECRET` | Shared key for signing requests. Omitting it disables signing. |

The worker needs a private, writable `state_dir` that survives restarts. For the systemd example, run `sudo install -d -o missive -g missive -m 0700 /opt/missive/.missive-webhooks`. The default ping interval for the JMAP event stream is 60 seconds.

## Verify and acknowledge each request

1. With signing enabled, require `X-Signature`. Compute HMAC-SHA256 over the original request bytes using the shared key. Compare `sha256=` followed by the lowercase hex digest with the header using a constant-time comparison. Verify before parsing JSON.
2. Record the `Idempotency-Key` with the accepted event. If that key has already been accepted, return success without processing it again.
3. Return a 2xx response within 15 seconds once the event is safely stored. Process slow work asynchronously. A timeout or any other status delays all later deliveries.

## Interpret the payload

| Event | Meaning |
| --- | --- |
| `email.received` | A new message is in Inbox and is neither a draft nor in Drafts or Sent. |
| `email.updated` | An existing message changed, for example when marked read or moved. |
| `email.deleted` | The server permanently removed the message. |

Received and updated events share this format. Times are Unix seconds. Setting `include_body = true` adds the first available plain-text part to `body_text`. That field can still be null.

```json
{
  "event": "email.received",
  "email_id": "M1234",
  "message_id": ["abc@example.com"],
  "thread_id": "T5678",
  "mailbox_ids": ["inbox-id"],
  "subject": "Design review",
  "from": [{"name": "Maya", "email": "maya@example.com"}],
  "to": [{"name": "Alex", "email": "alex@example.com"}],
  "cc": [],
  "reply_to": [],
  "in_reply_to": [],
  "references": [],
  "preview": "Can we meet on Thursday?",
  "body_text": null,
  "has_attachment": false,
  "sent_at": 1710000000,
  "received_at": 1710000001,
  "keywords": [],
  "size": 4096
}
```

A deletion carries only the event and message ID.

```json
{"event": "email.deleted", "email_id": "M1234"}
```

## Recover interrupted deliveries

The first run starts at the current JMAP state. It skips older mail. Each server, account and receiver URL combination has a separate checkpoint. Run one worker per combination and keep its state directory when upgrading. Changing the receiver URL starts a new history.

Missive retries failed requests in order. The delay starts at one second and doubles up to 60 seconds. A restart after acceptance but before the checkpoint is saved can repeat a request with the same key.

The checkpoint stores the JMAP cursor, pending event types and message IDs. Missive fetches current message data when resuming, so a retried payload may change. If a message has disappeared, Missive logs it and skips the unavailable payload. Recovery depends on the server retaining its change history. If change queries keep failing, inspect the worker logs before altering the checkpoint. Deleting it can lose pending deliveries.
