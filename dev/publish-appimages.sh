#!/bin/sh
# Publish every versioned AppImage in dist/ to its GitHub release.
# Usage: ./dev/publish-appimages.sh [--dry-run]
#
# Requires the GitHub CLI (gh) and an authenticated session unless --dry-run
# is used. The repository's origin remote selects the GitHub repository.
set -eu
cd "$(dirname "$0")/.."

dry_run=0
if [ "${1:-}" = "--dry-run" ]; then
    dry_run=1
    shift
fi
if [ "$#" -ne 0 ]; then
    echo "usage: $0 [--dry-run]" >&2
    exit 2
fi

if [ "$dry_run" -eq 0 ]; then
    if ! command -v gh >/dev/null 2>&1; then
        echo "error: GitHub CLI 'gh' is required (https://cli.github.com/)" >&2
        exit 1
    fi
    if ! gh auth status >/dev/null 2>&1; then
        echo "error: authenticate with 'gh auth login' first" >&2
        exit 1
    fi
fi

# Validate every file and its local tag before publishing anything.
found=0
for file in dist/*.AppImage; do
    [ -f "$file" ] || continue
    name=${file##*/}
    version=$(printf '%s\n' "$name" |
        sed -n 's/^Strix-Fans-v\([0-9][0-9.]*\)-x86_64\.AppImage$/\1/p')
    if [ -z "$version" ]; then
        echo "error: cannot determine the release version from $file" >&2
        exit 1
    fi
    if ! git rev-parse -q --verify "refs/tags/v$version" >/dev/null 2>&1; then
        echo "error: missing local tag v$version for $file" >&2
        exit 1
    fi
    found=1
done

if [ "$found" -eq 0 ]; then
    echo "error: no AppImage files found in dist/" >&2
    exit 1
fi

for file in dist/*.AppImage; do
    [ -f "$file" ] || continue
    name=${file##*/}
    version=$(printf '%s\n' "$name" |
        sed -n 's/^Strix-Fans-v\([0-9][0-9.]*\)-x86_64\.AppImage$/\1/p')
    tag="v$version"

    if [ "$dry_run" -eq 1 ]; then
        echo "would publish $file to GitHub release $tag"
        continue
    fi

    if gh release view "$tag" >/dev/null 2>&1; then
        echo ">> uploading $file to existing release $tag"
        gh release upload "$tag" "$file" --clobber
    else
        echo ">> creating release $tag with $file"
        gh release create "$tag" "$file" \
            --title "Strix Fans $tag" \
            --notes "Strix Fans $tag" \
            --verify-tag
    fi
done
