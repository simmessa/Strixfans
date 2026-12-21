#!/bin/sh
# Fetch a root-less Qt6 toolchain into a prefix (for machines without
# qt6-qtbase-devel installed). Includes libicu and libb2, which Qt6 needs
# at link/runtime but which are often absent or version-mismatched.
#
# Usage: ./dev/fetch-qt6.sh [PREFIX]     (default: $HOME/qt6)
set -eu

PREFIX=${1:-$HOME/qt6}
mkdir -p "$PREFIX"

PACKAGES="qt6-qtbase qt6-qtbase-devel qt6-qtbase-gui libb2 libicu"

for pkg in $PACKAGES; do
  url=$(dnf repoquery --location "$pkg.x86_64" 2>/dev/null | grep -v i686 | head -1 || true)
  if [ -z "$url" ]; then
    echo "error: cannot locate rpm for $pkg (is this Fedora/RHEL with dnf?)" >&2
    exit 1
  fi
  echo ">> $pkg"
  curl -sL -o "$PREFIX/$pkg.rpm" "$url"
  (cd "$PREFIX" && rpm2cpio "$pkg.rpm" | cpio -idm --quiet)
  rm -f "$PREFIX/$pkg.rpm"
done

echo
echo "Qt6 prefix ready: $PREFIX"
echo "Build with:"
echo "  QL=$PREFIX/usr/lib64"
echo "  LDFLAGS=\"-Wl,-rpath-link,$QL -Wl,-rpath,$QL -Wl,--disable-new-dtags\" cmake -S . -B build \\"
echo "    -DCMAKE_PREFIX_PATH=$QL/cmake -DCMAKE_LIBRARY_PATH=$QL"
echo "Run with:"
echo "  LD_LIBRARY_PATH=$PREFIX/usr/lib64 QT_PLUGIN_PATH=$PREFIX/usr/lib64/qt6/plugins ./build/strix-fans"