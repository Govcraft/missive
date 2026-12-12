# Missive release notes

## 0.7.0 (2026-12-12)

Missive now brings folders with unread mail into view and keeps the controls for composing and selecting messages within reach. The [mailbox guide](docs/mailbox.md) shows the new layout on desktop and mobile.

### What changes for users

- Standard mailboxes, the current folder and folders with unread mail appear by default. Subfolders share a parent heading. To restore the full tree, choose **Settings → Mailbox folders → Show all folders**.
- **Empty Junk** moves all messages in Junk to Trash after you confirm the count. **Move to Inbox** recovers messages from Junk, Trash or Archive. **Empty Trash** requires a separate confirmation and permanently deletes the messages.
- **Settings** groups appearance, folder visibility and browser alerts. The account menu also includes keyboard shortcuts in Mail.
- **Select unread** selects every unread message in the current folder or search, even on pages you have yet to load. The toolbar counts those messages separately so you can check the scope before acting.
- **Compose** stays above the folders. **Select all** and the message count stay below search. A toolbar below the list shows the selection count and lets you clear it.
- HTML messages start on a light background in dark mode. The reader, composer, calendar and contact views adapt to narrow screens.
- The sign-in and offline pages share the new design. Updated pages request the matching stylesheet on the first visit after an upgrade.

### Before upgrading from 0.6.0

No configuration or webhook payload changes are required. Plan for users to sign in again after the restart.

- **Source builds** must run `pnpm install --frozen-lockfile` and `pnpm run build` before `cargo build --release --locked`. Missive now serves fonts, HTMX and its event extension locally. The build also includes an updated Trix editor.
- **Container builds** regenerate the assets and check the executable version. Rebuild the image before replacing the running container.
- **Webhook installations** need to keep the existing checkpoint directory. Follow the [deployment checks](docs/deployment.md#verify-the-installation) after upgrading.

## 0.6.0

If you are upgrading from 0.5.x, address session storage and webhook delivery before starting the new version.

- **Redis sessions** in older installations could contain mailbox passwords. Invalidate old Missive session records, review retained snapshots and rotate affected passwords. Use Redis 6.2 or later. Each new login keeps its mailbox client in one process, so multiple instances require sticky routing.
- **Webhook receivers** must handle repeat deliveries. Deduplicate by `Idempotency-Key` and give the worker a persistent, writable [checkpoint directory](docs/webhooks.md#recover-interrupted-deliveries).
- **Mail and calendar** now check server responses before clearing messages and drafts, keep pending uploads with the original composer and request all event occurrences in the selected date range.
