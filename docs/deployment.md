# Deploy Missive over HTTPS

Give Missive its own hostname, such as `webmail.example.com`. Keep the JMAP server at a separate address, such as `https://mail.example.com`. Browsers connect to Missive. Missive connects to JMAP for each signed-in account.

Choose **Compose** to run the included HTTPS proxy or **systemd** to run the binary behind your own proxy. If you already run Missive, read the [upgrade notes](../CHANGELOG.md) first. A restart signs everyone out.

## Run the Compose stack

Point the webmail hostname at your host and make ports 80 and 443 reachable. The [Compose file](../docker-compose.yml) uses Traefik for HTTPS and Let's Encrypt for certificates. Traefik needs access to the Docker socket.

Create a private `.env` file alongside `docker-compose.yml`. Replace all three example values.

```dotenv
DOMAIN=webmail.example.com
ACME_EMAIL=admin@example.com
ACTON_JMAP_URL=https://mail.example.com
```

```sh
chmod 600 .env
docker compose config --quiet
docker compose up -d --build
docker compose ps
```

For Redis, add `ACTON_SESSION_STORAGE=redis` and `ACTON_SESSION_REDIS_URL=redis://redis:6379` to the same file. Start the stack with `docker compose --profile redis up -d --build`. Missive needs Redis to be reachable at startup.

## Run the binary with systemd

Start with a [release build](../README.md#from-source). On a new host, create the service account and install the binary and [unit](../deploy/missive.service) from the repository root.

```sh
sudo useradd --system --user-group --no-create-home missive
sudo install -d -m 0755 /opt/missive
sudo install -m 0755 target/release/missive /opt/missive/missive
sudo install -m 0644 deploy/missive.service /etc/systemd/system/missive.service
```

Save this example as `config.toml` after setting your JMAP URL. The loopback address assumes the reverse proxy runs on the same host.

```toml
jmap_url = "https://mail.example.com"
page_size = 50

[service]
name = "missive"
bind = "127.0.0.1"
port = 8080

[session]
storage = "memory"
secure = true
```

```sh
sudo install -o root -g missive -m 0640 config.toml /opt/missive/config.toml
sudo -u missive /opt/missive/missive sanity --config /opt/missive/config.toml
sudo systemctl daemon-reload
sudo systemctl enable --now missive
sudo systemctl status missive
```

Forward HTTPS requests to `http://127.0.0.1:8080`. Disable response buffering and allow long read timeouts on `/api/v1/events`. That connection carries server-sent events for mailbox updates.

## Choose configuration and session settings

Run `missive config` to print a starting configuration or `missive setup` for interactive setup. Keep `jmap_url` and `page_size` above the first TOML table. Keep credentials outside the repository.

On Linux, `missive` reads system settings from `/etc/acton-service/missive/config.toml`, then user settings from `$XDG_CONFIG_HOME/acton-service/missive/config.toml` (normally under `~/.config`), then `./config.toml`. Later values take precedence. Use `--config FILE` with `sanity` or `serve` to select one file. Environment variables override file settings in either case.

| Setting | Environment variable | Default |
| --- | --- | --- |
| `jmap_url` | `ACTON_JMAP_URL` | Required |
| `page_size` | `ACTON_PAGE_SIZE` | 50 messages |
| `service.bind` | `ACTON_SERVICE__BIND` | `0.0.0.0` |
| `service.port` | `ACTON_SERVICE__PORT` | `8080` |
| `session.storage` | `ACTON_SESSION__STORAGE` | `memory` |
| `session.redis_url` | `ACTON_SESSION__REDIS_URL` | Required for Redis |

For systemd, the supplied unit also loads `/opt/missive/.env` if present. Restrict it to root. A manual `sanity` invocation only sees variables in its own environment. The Compose stack passes the variables listed in its `environment` section.

**Use memory for a single process.** Redis 6.2 or later can store session metadata. Both backends keep mailbox authorization in the process that handled sign-in. Route each session to that same process when running multiple instances. Signing out closes its event stream and removes its mailbox client.

Mailbox access expires 24 hours after sign-in by default. Set `session.expiry_secs` to change the limit. If set, `session.inactivity_timeout_secs` supplies the client lifetime instead. Session updates do not extend that lifetime. With zero expiry and no inactivity timeout, Missive uses a browser session cookie and keeps the client for at most two weeks.

## Verify the installation

1. Check `/health` for liveness and `/ready` for readiness on your webmail hostname. These checks can pass even when JMAP is unreachable.
2. Sign in with a test account. Check that Inbox opens and that the account has Drafts, Sent, Trash and a sending identity.
3. Open Calendar and Contacts if the server supports them. For certificate errors, check the JMAP API hostname and certificate chain from the Missive host or container. Install a private CA root in that environment's trust store if needed.
4. If updates arrive only after a refresh, check that the proxy streams `/api/v1/events`. Inspect logs with `docker compose logs --tail 50 missive` or `sudo journalctl -u missive -n 50 --no-pager`.

For server-to-server notifications, configure the [webhook worker](webhooks.md) separately.
