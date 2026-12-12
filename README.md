<p align="center">
  <img src="static/images/missive.svg" width="84" height="84" alt="">
</p>

# Missive

Missive gives you a self-hosted web interface for mail, calendars and contacts. It connects to your existing JMAP server and runs as one Rust binary with the styles, scripts and fonts built in.

[Explore the mailbox](docs/mailbox.md) · [Deploy Missive](docs/deployment.md) · [Connect a webhook](docs/webhooks.md) · [See what changed](CHANGELOG.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="branding/screenshots/inbox-dark.png">
  <img src="branding/screenshots/inbox-light.png" alt="Missive shows folders with unread mail beside the message list and the open message.">
</picture>

## Will it work with my server?

Missive was built and tested with [Stalwart](https://stalw.art/). You need an HTTPS JMAP endpoint and an account with access to mail and a sending identity. For calendar events and contacts, check that your server supports the JMAP Calendars and Contacts extensions.

Your server stores messages, events and contacts. Missive keeps each signed-in mailbox connection in memory. You can run a single instance without a separate database.

## Try it locally

[Clone Missive](https://github.com/Govcraft/missive) and run one of the following builds from the repository root. Replace `https://mail.example.com` with your JMAP server's base URL. Both examples limit access to this computer and allow session cookies over local HTTP. For a shared installation, follow the [HTTPS deployment guide](docs/deployment.md).

### With Docker

```sh
docker build -t missive .
docker run --rm -p 127.0.0.1:8080:8080 \
  -e ACTON_JMAP_URL=https://mail.example.com \
  -e ACTON_SESSION__SECURE=false missive
```

### From source

Use stable Rust, Node.js 22 and the pnpm version in [package.json](package.json). Build the browser assets first so the release binary includes them.

```sh
pnpm install --frozen-lockfile
pnpm run build
cargo build --release --locked
ACTON_JMAP_URL=https://mail.example.com \
  ACTON_SERVICE__BIND=127.0.0.1 \
  ACTON_SESSION__SECURE=false \
  ./target/release/missive serve
```

### Check the connection

Open [Missive on localhost](http://127.0.0.1:8080) and sign in with your mail account. If the inbox fails to load, check that Missive can reach the JMAP server and trusts its certificate. The [deployment checks](docs/deployment.md#verify-the-installation) distinguish a running process from a working mailbox.

## Contribute

Follow the [build and test guide](docs/releasing.md) before opening a pull request. Describe the behavior you changed and how you verified it. Include desktop and phone screenshots for layout changes, using sample messages.

## License

You can use Missive under either the [MIT License](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE).

Copyright (c) 2025-2026 Govcraft
