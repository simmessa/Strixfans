#!/bin/sh
# Build a self-contained AppImage of Strix Fans. Needs no root privileges:
# all tools (standalone CPython, appimagetool, mksquashfs) are downloaded and
# extracted into a cache directory.
set -eu

REPO=$(cd "$(dirname "$0")" && pwd)
BUILD=${BUILD:-/tmp/strixfans-appimage}
CACHE=$BUILD/cache
DIST=$REPO/dist
mkdir -p "$CACHE" "$DIST"

PY_TAG="cpython-3.12.16+20261215-x86_64-unknown-linux-gnu-install_only_stripped"
PY_URL="https://github.com/astral-sh/python-build-standalone/releases/download/20261215/${PY_TAG}.tar.gz"
ATOOL_URL="https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
SQUASH_URL="http://fedora.ip-connect.info/linux/releases/44/Everything/x86_64/os/Packages/s/squashfs-tools-4.6.1-8.fc44.x86_64.rpm"

# ---------- tools (cached) ----------
if [ ! -x "$CACHE/appimagetool" ]; then
  echo ">> downloading appimagetool"
  curl -sL -o "$CACHE/appimagetool" "$ATOOL_URL"
  chmod +x "$CACHE/appimagetool"
fi

if [ ! -x "$CACHE/squashfs/usr/bin/mksquashfs" ]; then
  echo ">> extracting squashfs-tools"
  mkdir -p "$CACHE/squashfs"
  curl -sL -o "$CACHE/squashfs.rpm" "$SQUASH_URL"
  (cd "$CACHE/squashfs" && rpm2cpio ../squashfs.rpm | cpio -idm --quiet)
fi

if [ ! -x "$CACHE/python/usr/bin/python3" ]; then
  echo ">> downloading standalone CPython"
  mkdir -p "$CACHE/python"
  curl -sL "$PY_URL" | tar -xz -C "$CACHE/python" --strip-components=1
fi

# ---------- AppDir ----------
echo ">> assembling AppDir"
APPDIR=$BUILD/AppDir
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib"
cp -a "$CACHE/python/." "$APPDIR/usr/"
PY=$APPDIR/usr/bin/python3
SP=$APPDIR/usr/lib/python3.12/site-packages

echo ">> installing PySide6"
"$PY" -m pip install -q --no-cache-dir PySide6

echo ">> installing strixfans"
cp -a "$REPO/strixfans" "$SP/"

P=$SP/PySide6
echo ">> pruning unused Qt modules (~450 MB -> slim)"
# dev tools, headers, docs, QML runtime, translations
rm -rf "$P"/include "$P"/doc "$P"/scripts "$P"/support "$P"/typesystems \
       "$P"/designer "$P"/assistant "$P"/linguist "$P"/lrelease "$P"/lupdate \
       "$P"/qmlls "$P"/qmlformat "$P"/qsb "$P"/svgtoqml "$P"/balsam \
       "$P"/balsamui "$P"/Qt/qml "$P"/Qt/translations
# module bindings we never import (large: WebEngine/Quick/Qml/3D/Multimedia/…)
rm -f "$P"/Qt3D* "$P"/QtQuick* "$P"/QtQml* "$P"/QtWebEngine* "$P"/QtWeb* \
      "$P"/QtMultimedia* "$P"/QtCharts* "$P"/QtGraphs* "$P"/QtDataVisualization* \
      "$P"/QtLocation* "$P"/QtPositioning* "$P"/QtSensors* "$P"/QtSerial* \
      "$P"/QtSql* "$P"/QtTextToSpeech* "$P"/SpatialAudio* "$P"/QtNfc* \
      "$P"/QtBluetooth* "$P"/QtHttpServer* "$P"/QtRemoteObjects* "$P"/QtScxml* \
      "$P"/QtStateMachine* "$P"/QtHelp* "$P"/QtConcurrent* "$P"/QtPdf* \
      "$P"/QtDesigner* "$P"/QtUiTools* "$P"/QtTest* "$P"/QtOpenGLWidgets* \
      "$P"/*.pyi "$P"/PySide6_*.json
# matching native libs
rm -f "$P"/Qt/lib/libQt6Multimedia* "$P"/Qt/lib/libQt6Qml* "$P"/Qt/lib/libQt6Quick* \
      "$P"/Qt/lib/libQt6WebEngine* "$P"/Qt/lib/libQt63D* "$P"/Qt/lib/libQt6Charts* \
      "$P"/Qt/lib/libQt6Graphs* "$P"/Qt/lib/libQt6DataVisualization* \
      "$P"/Qt/lib/libQt6Location* "$P"/Qt/lib/libQt6Sensors* \
      "$P"/Qt/lib/libQt6Serial* "$P"/Qt/lib/libQt6Sql* "$P"/Qt/lib/libQt6TextToSpeech* \
      "$P"/Qt/lib/libQt6SpatialAudio* "$P"/Qt/lib/libQt6Nfc* "$P"/Qt/lib/libQt6Bluetooth* \
      "$P"/Qt/lib/libQt6HttpServer* "$P"/Qt/lib/libQt6RemoteObjects* \
      "$P"/Qt/lib/libQt6Scxml* "$P"/Qt/lib/libQt6StateMachine* "$P"/Qt/lib/libQt6Help* \
      "$P"/Qt/lib/libQt6ShaderTools* "$P"/Qt/lib/libQt6Pdf* "$P"/Qt/lib/libQt6WebChannel*
# optional unused plugins
rm -rf "$P"/Qt/plugins/certificatestores 2>/dev/null || true

# ---------- AppRun / desktop / icon ----------
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE=$(dirname "$(readlink -f "$0")")
exec "$HERE/usr/bin/python3" -m strixfans "$@"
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

# ---------- pack ----------
echo ">> packing AppImage"
ARCH=x86_64 \
PATH="$CACHE/squashfs/usr/bin:$PATH" \
APPIMAGE_EXTRACT_AND_RUN=1 \
"$CACHE/appimagetool" "$APPDIR" "$DIST/Strix-Fans-x86_64.AppImage"

echo ">> done: $DIST/Strix-Fans-x86_64.AppImage"
ls -lh "$DIST/Strix-Fans-x86_64.AppImage"