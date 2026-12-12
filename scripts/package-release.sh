#!/usr/bin/env bash
# Build local artifacts from one committed revision. Never tag or publish.
set -euo pipefail

root=$(git rev-parse --show-toplevel)
\cd "$root"
if [[ -n $(git status --porcelain) ]]; then
    echo 'Commit or set aside local changes before packaging.' >&2
    exit 1
fi
revision=$(git rev-parse HEAD)
engine=${CONTAINER_ENGINE:-docker}
work=$(mktemp -d)
container=
cleanup() {
    \cd "$root"
    if [[ -n "$container" ]]; then "$engine" rm "$container" >/dev/null; fi
    rm -rf -- "$work"
}
trap cleanup EXIT

# Keep ignored settings, local mail and old generated files out of both packages.
mkdir "$work/source" "$work/artifacts"
git archive "$revision" | tar -xf - -C "$work/source"
\cd "$work/source"
version=$(node -p "require('./package.json').version")
if [[ $(cargo pkgid --locked) != *"#missive@$version" ]]; then
    echo "Cargo and package.json versions differ." >&2
    exit 1
fi
out="$root/target/dist/$version-${revision:0:12}"
if [[ -e "$out" ]]; then
    echo "Already packaged at $out" >&2
    exit 1
fi
# Cargo verifies the extracted sources separately from the working checkout.
export CARGO_TARGET_DIR="$root/target/package-verify"
pnpm install --frozen-lockfile
pnpm run build
cargo package --locked
crate="missive-$version.crate"
cp "$CARGO_TARGET_DIR/package/$crate" "$work/artifacts/"
# Compare every asset against Cargo's extracted verification copy.
diff -qr static "$CARGO_TARGET_DIR/package/missive-$version/static"

image="localhost/missive:$version-${revision:0:12}"
if [[ ${engine##*/} == podman ]]; then export BUILDAH_FORMAT=docker; fi
"$engine" build -t "$image" .
platform=$("$engine" image inspect --format '{{.Os}}-{{.Architecture}}' "$image")
container=$("$engine" create "$image")
bundle="missive-$version-$platform"
mkdir "$work/$bundle"
"$engine" cp "$container:/usr/local/bin/missive" "$work/$bundle/missive"
"$work/$bundle/missive" --version | grep -Fx "missive $version"
cp LICENSE-APACHE LICENSE-MIT "$work/$bundle/"
cp static/vendor/*-LICENSE "$work/$bundle/"
printf '%s\n' "$revision" >"$work/$bundle/REVISION"
tar -czf "$work/artifacts/$bundle.tar.gz" -C "$work" "$bundle"
(
    \cd "$work/artifacts"
    sha256sum "$crate" "$bundle.tar.gz" >SHA256SUMS
    sha256sum --check SHA256SUMS
)
mkdir -p "$root/target/dist"
mv -T "$work/artifacts" "$out"
printf 'Artifacts: %s\nImage: %s\n' "$out" "$image"
