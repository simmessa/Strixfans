#!/bin/sh
# Build a self-contained AppImage of Strix Fans (Rust/egui).
#
# Unlike the old Qt build there is nothing to bundle: the binary only needs
# the system's standard desktop libraries (glibc, X11/Wayland, GL), which any
# desktop distro provides. appimagetool and, when the system lacks
# squashfs-tools, mksquashfs are downloaded/extracted into a cache dir; no
# root privileges needed.
set -eu

REPO=$(cd "$(dirname "$0")" && pwd)
BUILD=${BUILD:-/tmp/strixfans-appimage}
CACHE=$BUILD/cache
DIST=$REPO/dist
mkdir -p "$CACHE" "$DIST"

ATOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
SQUASH_URL="http://fedora.ip-connect.info/linux/releases/44/Everything/x86_64/os/Packages/s/squashfs-tools-4.6.1-8.fc44.x86_64.rpm"

# ---------- compile ----------
echo ">> cargo build --release"
cargo build --release --manifest-path "$REPO/Cargo.toml"
BIN=$REPO/target/release/strix-fans

# ---------- AppDir ----------
echo ">> assembling AppDir"
APPDIR=$BUILD/AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin"
cp "$BIN" "$APPDIR/usr/bin/strix-fans"

# ---------- AppRun / desktop / icon ----------
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/strix-fans" "$@"
EOF
chmod +x "$APPDIR/AppRun"

cp "$REPO/assets/icon.png" "$APPDIR/strixfans.png"
ln -sf strixfans.png "$APPDIR/.DirIcon"
cat > "$APPDIR/strixfans.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Strix Fans
GenericName=Fan Control
Comment=Fan, curve and power-mode control for ec_su_axb35
Exec=strixfans
Icon=strixfans
Terminal=false
Categories=System;HardwareSettings;
EOF

# ---------- tools (cached) ----------
if [ ! -x "$CACHE/appimagetool" ]; then
  echo ">> downloading appimagetool"
  curl -sL -o "$CACHE/appimagetool" "$ATOOL_URL"
  chmod +x "$CACHE/appimagetool"
fi
MKPATH="$PATH"
if ! command -v mksquashfs >/dev/null 2>&1; then
  if [ ! -x "$CACHE/squashfs/usr/bin/mksquashfs" ]; then
    echo ">> extracting squashfs-tools"
    mkdir -p "$CACHE/squashfs"
    curl -sL -o "$CACHE/squashfs.rpm" "$SQUASH_URL"
    (cd "$CACHE/squashfs" && rpm2cpio ../squashfs.rpm | cpio -idm --quiet)
  fi
  MKPATH="$CACHE/squashfs/usr/bin:$PATH"
fi

# ---------- pack ----------
# Pack to a temporary name first: the kernel refuses to open a running
# executable for writing (ETXTBSY), so rebuilding while the old AppImage
# is still mounted would fail. rename(2) over a running executable is
# allowed, so swapping the directory entry afterwards always works.
echo ">> packing AppImage"
VER=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' Cargo.toml | head -1)
OUT="Strix-Fans-v${VER}-x86_64.AppImage"
TMP="$DIST/.$OUT.tmp"
rm -f "$TMP"
ARCH=x86_64 \
PATH="$MKPATH" \
APPIMAGE_EXTRACT_AND_RUN=1 \
"$CACHE/appimagetool" "$APPDIR" "$TMP"
mv -f "$TMP" "$DIST/$OUT"

# Keep only the five newest versioned AppImages in dist. The file just
# built is always preserved, even if its mtime is not the newest.
ls -1t "$DIST"/Strix-Fans-v*-x86_64.AppImage 2>/dev/null |
    tail -n +6 |
    while IFS= read -r old; do
        [ "$old" = "$DIST/$OUT" ] || rm -f "$old"
    done

echo ">> done: $DIST/$OUT"
ls -lh "$DIST/$OUT"