#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C
: "${GITHUB_REF_NAME:?expected checked release tag}"
version=${GITHUB_REF_NAME#v}
root=$(pwd -P)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir AppIcon.iconset
src="$root/apps/candel-desktop/assets/icon.png"
for size in 16 32 128 256 512;do
  sips -z "$size" "$size" "$src" --out "AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size*2))
  sips -z "$double" "$double" "$src" --out "AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
app=stage/Candel.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
iconutil -c icns AppIcon.iconset -o "$app/Resources/AppIcon.icns"
install -m 755 "$root/target/aarch64-apple-darwin/release/candel" "$root/target/aarch64-apple-darwin/release/candel-desktop" "$app/MacOS/"
install -m 644 "$root/LICENSE" "$root/NOTICE" "$root/README.md" "$app/Resources/"
install -m 644 "$root/apps/candel-desktop/GPUI-LICENSE-APACHE" "$root/packaging/notices/Inter-OFL.txt" "$root/packaging/notices/JetBrainsMono-OFL.txt" "$app/Resources/"
for f in candel candel-desktop; do lipo -archs "$app/MacOS/$f" | grep -Fx arm64; done
"$app/MacOS/candel" --version | grep -Fx "candel $version"
# Report the actual deployment target encoded into both shipped binary files.
for f in candel candel-desktop;do
  vtool -show-build "$app/MacOS/$f" | awk '/^[[:space:]]*minos /{print $2}'
done > min-versions.txt
VER="$version" APP="$app" python3 - <<'PY'
import os, pathlib, plistlib
p = pathlib.Path(os.environ["APP"]) / "Info.plist"
versions = [tuple(map(int, x.split("."))) for x in pathlib.Path("min-versions.txt").read_text().splitlines()]
if len(versions) != 2:
    raise SystemExit("could not read both deployment targets")
meta = dict(CFBundleName="Candel", CFBundleDisplayName="Candel", CFBundleIdentifier="app.candel.desktop",
    CFBundleVersion=os.environ["VER"], CFBundleShortVersionString=os.environ["VER"], CFBundlePackageType="APPL",
    CFBundleExecutable="candel-desktop", CFBundleIconFile="AppIcon", NSHighResolutionCapable=True,
    LSMinimumSystemVersion=".".join(map(str, max(versions))))
p.write_bytes(plistlib.dumps(meta))
PY
plutil -lint "$app/Info.plist"
# Ad-hoc signing is not Developer ID signing or notarization. Never label it as such.
codesign --force --sign - "$app/MacOS/candel"
codesign --force --sign - "$app/MacOS/candel-desktop"
codesign --force --sign - stage/Candel.app
codesign --verify --deep --strict stage/Candel.app
ln -s /Applications stage/Applications
hdiutil create -volname Candel -srcfolder stage -format UDZO "$root/Candel-macos-aarch64.dmg"
hdiutil verify "$root/Candel-macos-aarch64.dmg"
