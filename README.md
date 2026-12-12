<p align="center">
  <img src="static/images/missive.svg" alt="Missive" width="128" height="128">
</p>

<h3 align="center">Self-hostable mail, calendar, and contacts</h3>

<p align="center">
  A personal information manager built with Rust that ships as a single binary.<br>
  Works with any JMAP-compliant mail server. No JavaScript framework required.
</p>

<p align="center">
  <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue" alt="License: MIT OR Apache-2.0"></a>
  <img src="https://img.shields.io/badge/rust-2024_edition-orange" alt="Rust 2024 Edition">
  <img src="https://img.shields.io/badge/JMAP-RFC_8620-green" alt="JMAP RFC 8620">
</p>

---

## Overview

Missive is a self-hostable PIM suite -- mail, calendar, and contacts -- that runs as a single binary with all assets embedded. It communicates with your mail server over [JMAP](https://jmap.io/) (RFC 8620), the modern successor to IMAP, and renders a responsive UI entirely server-side with HTMX. The result is a fast, lightweight frontend with no client-side JavaScript framework, no build-time asset pipeline to maintain, and no external file tree to deploy.

Missive is built on [acton-service](https://govcraft.github.io/acton-service/), a production-ready Rust backend framework that provides type-enforced API versioning, automatic health/readiness endpoints, structured logging, session management, and SSE broadcasting out of the box. Built and tested against [Stalwart Mail Server](https://stalw.art/), Missive works with any JMAP-compliant server.

## Features

Missive provides a complete webmail experience with calendar and contacts, installable as a progressive web app on desktop and mobile.

### Mail

- **Three-pane layout** -- mailbox sidebar, message list, and reading pane in a single view
- **Compose, reply, forward** -- rich text editor (Trix) with file attachments and CC/BCC
- **Full-text search** -- search across mailbox contents via JMAP query
- **Bulk actions** -- multi-select messages for delete, move, archive, spam, or read/unread toggling
- **Star and flag** -- mark important messages with `$flagged` keyword support
- **Move between folders** -- organize messages across mailboxes
- **HTML sanitization** -- safe rendering of HTML emails via Ammonia-based filtering

### Calendar and Contacts

- **Calendar view** -- browse and manage calendar events
- **Contact management** -- view and organize contacts
- **Unified navigation** -- switch between Mail, Calendar, and Contacts in the desktop header or the bottom bar on phones

### Experience

- **Progressive web app** -- installable on desktop and mobile for an app-like experience
- **Responsive layout** -- read one message at a time on phones and return to your place in the list
- **Dark mode** -- follow your system theme or switch manually. HTML mail keeps a light background by default so dark text stays legible.
- **Keyboard shortcuts** -- navigate, compose, reply, delete, and archive without a mouse
- **Browser notifications** -- opt-in push notifications for new mail arrivals

### Operations

- **Single binary** -- all static assets embedded via `rust-embed`; nothing to deploy but the executable
- **Session backends** -- in-memory or Redis session metadata with process-local mailbox access
- **Health checks** -- automatic `/health` (liveness) and `/ready` (readiness) endpoints
- **CLI tooling** -- interactive setup wizard (`missive setup`), configuration validator (`missive sanity`), and config generator (`missive config`)
- **Structured logging** -- JSON-formatted logs with optional systemd journald integration

### Integrations

- **Real-time updates** -- server-sent events (SSE) push new mail and mailbox changes to the browser instantly
- **Webhook delivery** -- HTTP POST notifications for email lifecycle events with optional HMAC-SHA256 signing
- **JMAP standard** -- works with any compliant server, not tied to a single vendor

## Screenshots

### Inbox

Compose stays above the folder list as you scroll. By default, the sidebar shows standard mailboxes, the selected folder, and custom folders with unread messages. An unread subfolder shows its parent path even if the parent has no unread mail.

To see every folder, open your account menu and choose **Settings → Mailbox folders → Show all folders**. Missive remembers this choice in your browser.

<p align="center">
  <img src="branding/screenshots/inbox-light.png" alt="Light inbox with folders, message list, and an open message" width="800">
  <img src="branding/screenshots/inbox-dark.png" alt="Dark inbox with a light HTML newsletter" width="800">
</p>

### Calendar

<p>
  <img src="branding/screenshots/calendar-light.png" alt="Calendar in light mode with event detail" width="49%">
  <img src="branding/screenshots/calendar-dark.png" alt="Calendar in dark mode with event detail" width="49%">
</p>

### Contacts

<p>
  <img src="branding/screenshots/contacts-light.png" alt="Contacts in light mode with contact detail" width="49%">
  <img src="branding/screenshots/contacts-dark.png" alt="Contacts in dark mode with contact detail" width="49%">
</p>

### Mobile

<p align="center">
  <img src="branding/screenshots/mobile-light.png" alt="Mobile inbox in light mode" width="31%">
  <img src="branding/screenshots/mobile-dark.png" alt="Mobile inbox in dark mode" width="31%">
  <img src="branding/screenshots/mobile-reader.png" alt="Reading an HTML newsletter on a phone in dark mode" width="31%">
</p>

## Getting Started

Missive requires a running JMAP-compliant mail server such as [Stalwart](https://stalw.art/). For building from source, you need stable Rust 1.89+ (2024 edition), Node.js 22+, and [pnpm](https://pnpm.io/).

### Quick Start: Binary

Build and run Missive directly on your machine.

```bash
# Clone and build
git clone https://github.com/Govcraft/missive.git
cd missive
pnpm install && pnpm run build
cargo build --release

# Generate a starter config
./target/release/missive config --output config.toml
# Edit config.toml to set your jmap_url

# Or run the interactive setup wizard
./target/release/missive setup

# Start the server
./target/release/missive
```

Open `http://localhost:8080` and log in with your mail server credentials.

### Quick Start: Docker

```bash
docker build -t missive .
docker run -p 8080:8080 \
  -e ACTON_JMAP_URL=https://your-mail-server.example.com \
  missive
```

The Docker image uses a multi-stage build that produces a minimal Debian-based runtime image. A built-in health check pings `/health` every 30 seconds.

## Configuration

Missive uses a layered configuration system powered by acton-service's [Figment-based config](https://govcraft.github.io/acton-service/docs/configuration). Environment variables take precedence over config files and use the `ACTON_` prefix.

Both `serve` and `sanity` use the same configuration loader. Pass `--config FILE` to select a specific file. Place `jmap_url` and `page_size` at the root, above `[service]`. Acton rejects unknown keys inside `[service]`.

Calendar and contacts require an HTTPS JMAP API URL with a trusted certificate matching the server hostname. For a private certificate authority, install its root certificate in the trust store of the host or container running Missive.

### Config File

```toml
jmap_url = "https://mail.example.com"
page_size = 50

[service]
name = "missive"
port = 8080

[session]
storage = "memory"                        # "memory" or "redis"
redis_url = "redis://localhost:6379"       # required when storage = "redis"
```

Place the file in any of these locations (highest priority first):

1. `./config.toml` (working directory)
2. `~/.config/acton-service/missive/config.toml`
3. `/etc/acton-service/missive/config.toml`

### Environment Variables

| Variable | Description | Default |
|----------|-------------|---------|
| `ACTON_JMAP_URL` | Base URL of your JMAP mail server | *(required)* |
| `ACTON_PAGE_SIZE` | Number of emails per page | `50` |
| `ACTON_SERVICE_PORT` | HTTP listen port | `8080` |
| `ACTON_SERVICE_NAME` | Service name for logging | `missive` |
| `ACTON_SESSION_STORAGE` | Session backend: `memory` or `redis` | `memory` |
| `ACTON_SESSION_REDIS_URL` | Redis connection string | *(required if redis)* |

### Session Backends

**Memory** is the default. Each login gets a new session ID and its own JMAP client. Only the client in the Missive process holds the mailbox authorization header. Both backends store an authentication marker and session metadata. Restarting Missive requires everyone to sign in again.

Logging out closes that session’s event stream and removes its client, even if deleting the session record fails. Clients also expire after `session.expiry_secs` from login (default 86,400 seconds). If configured, `session.inactivity_timeout_secs` supplies the lifetime instead. Session metadata updates cannot extend this limit. With `expiry_secs = 0`, the browser uses a session cookie and the server retains the client for at most two weeks.

**Redis 6.2 or newer** supports the [SET EXAT](https://redis.io/docs/latest/commands/set/) expiry option used by the session store. Missive stores session metadata in Redis when you set `session.storage = "redis"` and provide a `redis_url`. Configure sticky routing for multiple instances so all requests for a session reach the process that authenticated it. A different instance will require a new login.

When upgrading, invalidate old Missive session records in Redis. Earlier versions stored mailbox passwords there. Review retained snapshots and rotate affected passwords.

## Deployment

Missive supports three deployment models: Docker Compose with automatic HTTPS, systemd for bare-metal servers, and manual reverse proxy configurations.

### Docker Compose with Traefik

The included `docker-compose.yml` sets up Missive behind Traefik with automatic HTTPS via Let's Encrypt.

```bash
# Create a .env file
cat > .env << 'EOF'
DOMAIN=mail.example.com
ACME_EMAIL=admin@example.com
ACTON_JMAP_URL=https://your-mail-server.example.com
EOF

# Start the stack
docker compose up -d
```

To enable Redis-backed sessions, add these to your `.env` and activate the Redis profile:

```bash
echo 'ACTON_SESSION_STORAGE=redis' >> .env
echo 'ACTON_SESSION_REDIS_URL=redis://redis:6379' >> .env

docker compose --profile redis up -d
```

### Systemd Service

A hardened unit file is provided at `deploy/missive.service` with `ProtectSystem=strict`, `ProtectHome=true`, and `NoNewPrivileges=true`.

```bash
# Install the binary
sudo cp target/release/missive /opt/missive/
sudo cp deploy/missive.service /etc/systemd/system/

# Create the service user and environment file
sudo useradd --system --create-home missive
sudo tee /opt/missive/.env << 'EOF'
ACTON_JMAP_URL=https://your-mail-server.example.com
ACTON_SERVICE_PORT=8080
EOF

# Enable and start
sudo systemctl daemon-reload
sudo systemctl enable --now missive
```

### Reverse Proxy

Missive binds to `0.0.0.0:8080` by default. When running behind nginx, Caddy, or Traefik, forward traffic to that port and configure for SSE:

- **Disable response buffering** for `/api/v1/events` so server-sent events stream correctly
- **Extend read timeouts** -- SSE connections are long-lived
- **WebSocket is not required** -- Missive uses SSE, not WebSockets

Use `/health` for liveness probes and `/ready` for readiness checks.

## Webhooks

Missive can deliver HTTP POST notifications for email lifecycle events, enabling integrations without polling. A background worker monitors JMAP state changes and posts structured JSON payloads to your configured endpoint.

### Webhook Configuration

```toml
[background_worker]
enabled = true

[webhook]
url = "https://your-app.example.com/webhook"
include_body = false
ping_interval = 60
```

Supply the account and signing key through `ACTON_WEBHOOK__JMAP_USERNAME`, `ACTON_WEBHOOK__JMAP_PASSWORD`, and `ACTON_WEBHOOK__SECRET`. Use a protected environment file or a secret manager. The double underscore separates the table from the key.

| Field | Description | Default |
|-------|-------------|---------|
| `url` | Endpoint to receive webhook POST requests | *(required)* |
| `secret` | HMAC-SHA256 signing key (omit to disable signing) | *(none)* |
| `jmap_username` | JMAP account for monitoring state changes | *(required)* |
| `jmap_password` | Password for the JMAP account | *(required)* |
| `include_body` | Include email body text in payloads | `false` |
| `ping_interval` | JMAP EventSource ping interval in seconds | `60` |
| `state_dir` | Private writable directory for durable delivery checkpoints | `.missive-webhooks` |

### Delivery and recovery

On first startup the worker starts at the current JMAP email state. Use a persistent volume for `state_dir` in containers. Each JMAP server, account and receiver URL combination has its own checkpoint and permits one active worker. Changing the endpoint starts a separate delivery history.

Return a 2xx status after accepting an event. Missive gives each POST 15 seconds and does not follow redirects. It retries failures in order after 1, 2, 4 and up to 60 seconds between attempts. An unavailable receiver blocks subsequent deliveries. Deduplicate on the `Idempotency-Key` header. If the worker stops after a receiver accepts a POST but before Missive saves the acknowledgement, the same event can arrive again with the same key.

Missive saves the JMAP cursor, pending event kinds and email IDs. It keeps bodies and credentials out of the checkpoint. After a restart, pending events use the current JMAP message data. If JMAP reports that a message has disappeared, Missive logs it and skips the unavailable payload. Recovery depends on the server retaining the change history. Missive retries failed change queries without resetting the cursor.

### Event Types

| Event | Trigger |
|-------|---------|
| `email.received` | New inbox message, excluding drafts and sent mail |
| `email.updated` | Email flags or mailbox assignment changes |
| `email.deleted` | Email permanently deleted |

### Payload Format

Payloads for `email.received` and `email.updated` events:

```json
{
  "event": "email.received",
  "email_id": "M1234",
  "message_id": ["<abc@example.com>"],
  "thread_id": "T5678",
  "mailbox_ids": ["inbox-id"],
  "subject": "Hello",
  "from": [{"name": "Alice", "email": "alice@example.com"}],
  "to": [{"name": "Bob", "email": "bob@example.com"}],
  "cc": [],
  "reply_to": [],
  "in_reply_to": [],
  "references": [],
  "preview": "First 256 characters...",
  "body_text": null,
  "has_attachment": false,
  "sent_at": 1710000000,
  "received_at": 1710000001,
  "keywords": ["$seen"],
  "size": 4096
}
```

Payloads for `email.deleted` events contain only `event` and `email_id`.

### HMAC Signing

When a `secret` is configured, every POST includes an `X-Signature` header:

```
X-Signature: sha256=734cc62f32841568f45715aeb9f4d7891324e6d948e4c6c60c0621cdac48623a
```

Verify by computing HMAC-SHA256 of the raw request body with your secret and comparing to the hex digest after the `sha256=` prefix.

## Architecture

Missive acts as a thin translation layer between HTMX in the browser and JMAP on the server. There is no intermediate database -- all state lives on your mail server. Every request flows through the same pipeline:

```
Browser                   Missive                        Mail Server
  |                         |                                |
  |  HTTP/HTMX request      |                                |
  |------------------------>|                                |
  |                         |  AuthenticatedClient           |
  |                         |  extractor validates session,  |
  |                         |  retrieves cached JMAP client  |
  |                         |                                |
  |                         |  JMAP request (RFC 8620)       |
  |                         |------------------------------->|
  |                         |                                |
  |                         |  JMAP response                 |
  |                         |<-------------------------------|
  |                         |                                |
  |  HTML partial (HTMX)   |  Askama template renders       |
  |<------------------------|  response as HTML fragment     |
  |                         |                                |
  |  SSE: new mail push     |  JMAP EventSource bridge       |
  |<........................|<...............................|
```

JMAP clients are cached per session to avoid re-authentication on each request. Emails are sent using JMAP's two-step pattern: `Email/set` creates the message in Drafts, then `EmailSubmission/set` submits it and moves it to Sent.

### Tech Stack

| Layer | Technology |
|-------|-----------|
| Language | Rust (2024 edition, `#![forbid(unsafe_code)]`) |
| HTTP framework | axum |
| Service framework | [acton-service](https://govcraft.github.io/acton-service/) |
| Protocol | JMAP ([jmap-client](https://crates.io/crates/jmap-client)) |
| Templates | Askama (compiled, type-checked at build time) |
| Interactivity | HTMX + server-sent events |
| Styling | Tailwind CSS v4 |
| Rich text editor | Trix |
| HTML sanitization | Ammonia |
| Asset embedding | rust-embed |

## Development

Missive uses standard Rust tooling with a Tailwind CSS build step for frontend assets.

### Build from Source

```bash
pnpm install
pnpm run build          # Build vendor assets + CSS
cargo check             # Quick compile verification
cargo build             # Full build

# Watch mode for CSS changes (run in a separate terminal)
pnpm run dev:css
```

### Running Tests

```bash
pnpm exec playwright install chromium    # Once per browser version
pnpm test                                # Browser tests with mock responses
cargo nextest run                        # Rust tests excluding live accounts
cargo nextest run jmap::tests            # Module-specific tests
cargo nextest run parse_recipient_emails # Tests matching a name
```

### Linting

```bash
cargo clippy
```

The codebase enforces `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used)]`. Clippy lints are always fixed at the source, never suppressed with directives.

## Contributing

Contributions are welcome. To get started:

1. Fork the repository and create a feature branch
2. Run `cargo clippy` and `cargo nextest run` before submitting
3. Follow the [Conventional Commits](https://www.conventionalcommits.org/) specification for commit messages
4. Open a pull request with a clear description of the change

## License

You may use Missive under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE).

Copyright (c) 2025-2026 Govcraft
