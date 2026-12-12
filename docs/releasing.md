# Build, test and package Missive

For a contribution, run the checks below and describe the user-visible change in your pull request. For a release, also review the dependency reports, package a clean commit and test the extracted binary. Packaging leaves the artifacts on your machine.

## Build and test a checkout

Use stable Rust with rustfmt, Clippy and cargo-nextest. For the browser build, use Node.js 22 and the pnpm version in [package.json](../package.json). Install Chromium once per Playwright version with `pnpm exec playwright install chromium` or set `CHROMIUM_PATH` to an existing Chromium executable.

```sh
pnpm install --frozen-lockfile
pnpm run build
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo nextest run --locked
pnpm test
```

The default Rust run skips tests that need live mailbox credentials. The browser tests use fixtures. For a quick compile check, use `cargo check --locked`. During layout work, run `pnpm run dev:css` in another terminal.

The Rust server renders Askama templates and returns HTML fragments to HTMX. Tailwind scans the templates, route markup and composer script. A release build embeds the contents of `static/`, so regenerate the assets before compiling. When changing the stylesheet, update the cache version in `static/sw.js` and the matching query string in that file, `templates/base.html` and `static/offline.html` together.

## Review a release candidate

1. Compare the changes with the previous version. Match the version in `Cargo.toml`, `Cargo.lock` and `package.json`. Record user-visible changes and upgrade steps in the [release notes](../CHANGELOG.md).
2. Run `pnpm audit` and `cargo audit`. For each Rust finding, check whether the target builds that package with `cargo tree --locked --edges normal,build --target x86_64-unknown-linux-gnu -i PACKAGE`. Substitute the actual target and crate name. Review the affected versions, features and compiler requirements before deciding whether to proceed.
3. Review `git status --short` and `git diff --check`. Keep local configuration, credentials and private review notes out of the commit. Use signed [Conventional Commits](https://www.conventionalcommits.org/).
4. Confirm that the screenshots and setup commands still match the candidate. Use sample accounts for screenshots.

For 0.7.0, keep the stable toolchain selected in [rust-toolchain.toml](../rust-toolchain.toml). The lockfile includes `curve25519-dalek` 4.1.3. Its AVX-512 backend affected by `RUSTSEC-2026-0620` requires nightly Rust. Recheck the dependency chain when updating acton-service.

## Package a clean commit

On Linux, run the [packaging script](../scripts/package-release.sh) from a clean Git checkout with Docker or Podman. Use the default platform for your host so the script can run the binary it extracts.

```sh
scripts/package-release.sh
```

For Podman, use `CONTAINER_ENGINE=podman scripts/package-release.sh`. The script exports the current commit, builds the assets, verifies the Cargo package and compares its static files with the build output. It then builds a local image, checks the executable version and writes a Cargo package, a compressed binary archive and `SHA256SUMS` under `target/dist/`. Each output directory identifies the version and commit.

## Verify the exact artifacts

1. In the output directory, run `sha256sum --check SHA256SUMS`. Inspect the archive contents and confirm that they contain no local configuration.
2. Extract the binary archive into an empty directory. Run `./missive --version` from the extracted folder. Follow the [local startup example](../README.md#from-source) with that binary and a test JMAP account.
3. Check [readiness and sign-in](deployment.md#verify-the-installation). Open the app on desktop and a phone. Confirm that a light HTML message stays readable in dark mode, **Compose** stays above long folder lists and the selection controls stay under search as more messages load. Use **Select unread** in a folder with unread messages beyond the first page. Verify the total and uncheck one message before marking the rest read.
4. Before publishing, date the release notes and repeat packaging if the commit changes. Use the repository's `v` tag prefix and verify that the tag and packaged revision agree. Keep the previous binary and configuration available for rollback. Preserve webhook checkpoints across replacements.
