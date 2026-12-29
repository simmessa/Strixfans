#!/bin/sh
# Publish missing versioned AppImages in dist/ to their GitHub releases.
# Usage: ./dev/publish-appimages.sh [--dry-run] [--force-push]
#
# Existing releases are skipped unless --force-push is given. Requires the
# GitHub CLI (gh) and an authenticated session unless --dry-run is used;
# --dry-run does not contact GitHub. The origin remote selects the repository.
set -eu
cd "$(dirname "$0")/.."

dry_run=0
force_push=0
usage() {
    echo "usage: $0 [--dry-run] [--force-push]" >&2
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --dry-run) dry_run=1 ;;
        --force-push) force_push=1 ;;
        *)
            usage
            exit 2
            ;;
    esac
    shift
done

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

notes_dir=$(mktemp -d)
trap 'rm -rf "$notes_dir"' EXIT

# Build release notes from the commits since the previous release tag.
# Feature commits are listed separately from fixes; release/chore commits are
# intentionally omitted.
write_release_notes() {
    notes_tag=$1
    notes_path=$2
    notes_previous=$(git describe --tags --abbrev=0 "$notes_tag^" 2>/dev/null || true)
    if [ -n "$notes_previous" ]; then
        notes_range="$notes_previous..$notes_tag"
    else
        notes_range="$notes_tag"
    fi

    notes_features=$(git log --no-merges --reverse --pretty=format:'%s' "$notes_range" |
        sed -n 's/^feat: //p' | sed 's/^/- /')
    notes_fixes=$(git log --no-merges --reverse --pretty=format:'%s' "$notes_range" |
        sed -n 's/^fix: //p' | sed 's/^/- /')

    {
        if [ -n "$notes_features" ]; then
            echo "## New features"
            echo
            printf '%s\n' "$notes_features"
        fi
        if [ -n "$notes_fixes" ]; then
            if [ -n "$notes_features" ]; then
                echo
            fi
            echo "## Fixes"
            echo
            printf '%s\n' "$notes_fixes"
        fi
        if [ -z "$notes_features" ] && [ -z "$notes_fixes" ]; then
            echo "No feature or fix commits in this release."
        fi
    } > "$notes_path"
}

for file in dist/*.AppImage; do
    [ -f "$file" ] || continue
    name=${file##*/}
    version=$(printf '%s\n' "$name" |
        sed -n 's/^Strix-Fans-v\([0-9][0-9.]*\)-x86_64\.AppImage$/\1/p')
    tag="v$version"
    release_exists=0
    if [ "$dry_run" -eq 0 ] && gh release view "$tag" >/dev/null 2>&1; then
        release_exists=1
    fi

    if [ "$release_exists" -eq 1 ] && [ "$force_push" -eq 0 ]; then
        echo ">> skipping $tag (release already exists; use --force-push to update)"
        continue
    fi

    notes_path="$notes_dir/$tag.md"
    write_release_notes "$tag" "$notes_path"

    if [ "$dry_run" -eq 1 ]; then
        echo "would publish $file to GitHub release $tag"
        echo "release notes:"
        sed 's/^/  /' "$notes_path"
        continue
    fi

    if [ "$release_exists" -eq 1 ]; then
        echo ">> updating release notes for $tag"
        gh release edit "$tag" --notes-file "$notes_path"
        echo ">> uploading $file to existing release $tag"
        gh release upload "$tag" "$file" --clobber
    else
        echo ">> creating release $tag with $file"
        gh release create "$tag" "$file" \
            --title "Strix Fans $tag" \
            --notes-file "$notes_path" \
            --verify-tag
    fi
done
