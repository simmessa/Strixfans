#!/bin/sh
# Install the newest AppImage from dist/ for the current user and add a
# desktop entry so KDE's launcher shows Strix Fans. No root needed: only
# the entry and icon live under ~/.local/share. Re-run after every new
# release.
#
# usage: ./install.sh [install-folder]   (default: ~/Apps)
set -eu

repo=$(cd "$(dirname "$0")" && pwd)
dist="$repo/dist"

# newest build wins
latest=$(ls -1t "$dist"/*.AppImage 2>/dev/null | head -n1 || true)
if [ -z "$latest" ]; then
    echo "install.sh: no AppImage in $dist - run ./build-appimage.sh first" >&2
    exit 1
fi

bindir=${1:-$HOME/Apps}
case $bindir in
    "~") bindir=$HOME ;;
    "~/"*) bindir="$HOME/${bindir#\~/}" ;;
esac
apps="$HOME/.local/share/applications"
icondir="$HOME/.local/share/icons/hicolor/512x512/apps"
mkdir -p "$bindir" "$apps" "$icondir"

name=$(basename "$latest")
# the install folder holds exactly this one AppImage: drop older builds
# and the pre-versioning stable-name copy if present
for old in "$bindir"/Strix-Fans-*.AppImage; do
    [ -e "$old" ] || continue
    rm -f "$old"
done
rm -f "$bindir/strix-fans"
install -m 0755 "$latest" "$bindir/$name"

# icon: prefer the repo asset, else extract it from the AppImage itself
icon="$icondir/strix-fans.png"
have_icon=0
if [ -f "$repo/assets/icon.png" ]; then
    install -m 0644 "$repo/assets/icon.png" "$icon"
    have_icon=1
else
    tmp=$(mktemp -d)
    (cd "$tmp" && "$latest" --appimage-extract >/dev/null 2>&1) || true
    if [ -f "$tmp/squashfs-root/strixfans.png" ]; then
        install -m 0644 "$tmp/squashfs-root/strixfans.png" "$icon"
        have_icon=1
    fi
    rm -rf "$tmp"
fi

if [ "$have_icon" = 1 ]; then
    icon_ref="$icon"
else
    icon_ref="strix-fans"
fi

cat > "$apps/strix-fans.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.5
Name=Strix Fans
GenericName=Fan control
Comment=EC fan curves and power modes for Strix Halo
Exec="$bindir/$name"
Icon=$icon_ref
Terminal=false
Categories=System;HardwareSettings;
Keywords=fan;ec;strix;power;
StartupNotify=true
EOF

command -v update-desktop-database >/dev/null 2>&1 &&
    update-desktop-database "$apps" >/dev/null 2>&1 || true

echo "installed $name -> $bindir/$name"
echo "desktop entry: $apps/strix-fans.desktop"
echo "launch from the app launcher or run $bindir/$name"