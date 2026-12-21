#!/bin/sh
# Build a self-contained AppImage of Strix Fans (C++/Qt6).
#
# Requires: cmake, a C++17 compiler and Qt6 dev packages (e.g.
# `dnf install qt6-qtbase-devel cmake gcc-c++`). appimagetool and, when the
# system lacks squashfs-tools, mksquashfs are downloaded/extracted into a
# cache dir; no root privileges needed.
set -eu

REPO=$(cd "$(dirname "$0")" && pwd)
BUILD=${BUILD:-/tmp/strixfans-appimage}
CACHE=$BUILD/cache
DIST=$REPO/dist
mkdir -p "$CACHE" "$DIST"

ATOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
SQUASH_URL="http://fedora.ip-connect.info/linux/releases/44/Everything/x86_64/os/Packages/s/squashfs-tools-4.6.1-8.fc44.x86_64.rpm"

# ---------- compile ----------
echo ">> building"
CMAKE_ARGS=""
if [ -n "${QT_PREFIX:-}" ]; then
  # rpath (not runpath) so transitive Qt deps (e.g. libQt6DBus) resolve
  # inside the prefix instead of leaking to a system Qt of a different version
  QL="$QT_PREFIX/usr/lib64"
  CMAKE_ARGS="-DCMAKE_PREFIX_PATH=$QT_PREFIX -DCMAKE_LIBRARY_PATH=$QL"
  # rpath (not runpath) so transitive Qt deps (e.g. libQt6DBus) resolve
  # inside the prefix instead of leaking to a system Qt of a different version
  export LDFLAGS="-Wl,-rpath-link,$QL -Wl,-rpath,$QL -Wl,--disable-new-dtags"
fi
cmake -S "$REPO" -B "$BUILD/build" -DCMAKE_BUILD_TYPE=Release $CMAKE_ARGS >/dev/null
cmake --build "$BUILD/build" -j"$(nproc)" >/dev/null
BIN=$BUILD/build/strix-fans

# ---------- AppDir ----------
echo ">> assembling AppDir"
APPDIR=$BUILD/AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/plugins"
cp "$BIN" "$APPDIR/usr/bin/strix-fans"

echo ">> bundling Qt libraries"
# first pass: locate the Qt lib dir; second pass: resolve transitive deps
QLIB=$(ldd "$BIN" | awk '/libQt6Widgets\./ {print $3; exit}')
QLIB=${QLIB:-$(ldd "$BIN" | awk '/libQt6Core\./ {print $3; exit}')}
QLIBDIR=$(dirname "${QLIB:-/nonexistent}")
for lib in $(LD_LIBRARY_PATH="$QLIBDIR" ldd "$BIN" | awk '{print $3}' | grep -E 'libQt6|libb2' || true); do
  [ -f "$lib" ] && cp -L "$lib" "$APPDIR/usr/lib/"
done

PLUG=""
LIBDIR=$(dirname "$(ldd "$BIN" | awk '/libQt6Core\./ {print $3; exit}')")
for cand in "$LIBDIR/qt6/plugins" /usr/lib64/qt6/plugins /usr/lib/qt6/plugins; do
  if [ -d "$cand/platforms" ]; then PLUG=$cand; break; fi
done
if [ -n "$PLUG" ]; then
  for p in platforms imageformats styles iconengines; do
    [ -d "$PLUG/$p" ] && cp -r "$PLUG/$p" "$APPDIR/usr/plugins/"
  done
else
  echo "   warning: Qt plugin dir not found, AppImage may need host Qt plugins" >&2
fi

# ---------- AppRun / desktop / icon ----------
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export QT_PLUGIN_PATH="$HERE/usr/plugins"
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
echo ">> packing AppImage"
ARCH=x86_64 \
PATH="$MKPATH" \
APPIMAGE_EXTRACT_AND_RUN=1 \
"$CACHE/appimagetool" "$APPDIR" "$DIST/Strix-Fans-x86_64.AppImage"

echo ">> done: $DIST/Strix-Fans-x86_64.AppImage"
ls -lh "$DIST/Strix-Fans-x86_64.AppImage"