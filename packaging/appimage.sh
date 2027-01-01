#!/bin/bash
# Packs the built program as one AppImage file.
#
# Tauri's own AppImage carries a whole copy of the web view, about 80 MB. This
# one uses the web view that the system already has, so it stays small. If it
# is missing, the start script says how to get it.
#
# Usage: packaging/appimage.sh <program> <version> <output folder>
set -euo pipefail

program=$1 version=$2 out=$3
here=$(cd "$(dirname "$0")/.." && pwd)
arch=$(uname -m)
release=https://github.com/AppImage/type2-runtime/releases/download/20251108
case $arch in
  x86_64) sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "No AppImage for $arch" >&2; exit 1 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/app
mkdir -p "$app/usr/bin" "$app/usr/share/licenses/droiddock" "$out"
install -m 755 "$program" "$app/usr/bin/droiddock"
install -m 755 "$here/packaging/AppRun" "$app/AppRun"
install -m 644 "$here/packaging/droiddock.desktop" "$app/droiddock.desktop"
install -m 644 "$here/src-tauri/icons/icon.png" "$app/droiddock.png"
ln -s droiddock.png "$app/.DirIcon"
cp "$here/THIRD-PARTY.md" "$here/vendor/scrcpy/LICENSE" "$app/usr/share/licenses/droiddock/"

curl -fsSL --retry 3 -o "$work/runtime" "$release/runtime-$arch"
echo "$sum  $work/runtime" | sha256sum --check --quiet
mksquashfs "$app" "$work/files" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet -no-progress
file=$out/DroidDock-$version-$arch.AppImage
cat "$work/runtime" "$work/files" > "$file"
chmod +x "$file"
echo "$file"
