#!/bin/sh
# Cut a Strix Fans release: bump the version, verify, build, commit and tag.
# Usage: ./dev/release.sh <version>   (e.g. 0.3.0)
set -eu
cd "$(dirname "$0")/.."

V=${1:?usage: release.sh <version>}
case "$V" in
    [0-9]*) ;;
    *) echo "version must start with a digit" >&2; exit 1 ;;
esac

if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "refusing: working tree has uncommitted changes" >&2
    exit 1
fi
if git rev-parse -q --verify "refs/tags/v$V" >/dev/null; then
    echo "tag v$V already exists" >&2
    exit 1
fi

sed -i "s/^version = \"[^\"]*\"/version = \"$V\"/" Cargo.toml

cargo test --quiet
cargo build --release
./build-appimage.sh

git add Cargo.toml Cargo.lock
git commit -q -m "chore: release v$V

Prompt:
You should add a tag/version to this app, and increment after each new
release

Model:
Qwen4-35B-A3B

Changes:
- Cargo.toml/Cargo.lock version bumped to $V
- release binary and AppImage rebuilt and verified by the test suite
"
git tag "v$V"
echo "released v$V  (tag $(git rev-parse --short "v$V"))"