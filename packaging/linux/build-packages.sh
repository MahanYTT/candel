#!/usr/bin/env bash
# Package the checked-out release. Distribution is tested on this Ubuntu base,
# not asserted for every Linux distro. System graphics drivers stay external.
set -euo pipefail
export LC_ALL=C
: "${GITHUB_REF_NAME:?expected checked release tag}"
version=${GITHUB_REF_NAME#v}
root=$(pwd -P)
bin="$root/target/x86_64-unknown-linux-gnu/release"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
app="$work/deb-root"
install -d "$app/DEBIAN" "$app/usr/bin" "$app/usr/share/applications" \
  "$app/usr/share/icons/hicolor/512x512/apps" "$app/usr/share/doc/candel-desktop" debian
install -m 755 "$bin/candel-desktop" "$bin/candel" "$app/usr/bin/"
install -m 644 "$root/apps/candel-desktop/assets/icon.png" "$app/usr/share/icons/hicolor/512x512/apps/candel.png"
install -m 644 "$root/LICENSE" "$root/NOTICE" "$root/README.md" "$app/usr/share/doc/candel-desktop/"
install -m 644 "$root/apps/candel-desktop/GPUI-LICENSE-APACHE" "$root/packaging/notices/Inter-OFL.txt" "$root/packaging/notices/JetBrainsMono-OFL.txt" "$app/usr/share/doc/candel-desktop/"
cat > debian/control <<'EOF'
Source: candel
Section: utils
Priority: optional
Maintainer: MahanYTT <101498355+MahanYTT@users.noreply.github.com>
Standards-Version: 4.7.0

Package: candel-desktop
Architecture: amd64
Description: Candel charting workspace
EOF
# Resolve dependencies from both actual ELF binaries. No obsolete WebKit deps.
deps=$(dpkg-shlibdeps -O -e"$app/usr/bin/candel-desktop" -e"$app/usr/bin/candel" | sed -n 's/^shlibs:Depends=//p')
test -n "$deps"
{
  printf 'Package: candel-desktop\nVersion: %s\nArchitecture: amd64\n' "$version"
  printf 'Section: utils\nPriority: optional\n'
  printf 'Maintainer: MahanYTT <101498355+MahanYTT@users.noreply.github.com>\nHomepage: https://candel.app/\nDepends: %s\n' "$deps"
  printf 'Description: Candel native market charting workspace and local analysis CLI\n'
} > "$app/DEBIAN/control"
cat > "$app/usr/share/applications/candel.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Candel
Comment=Explore exchange-qualified observations and local chart files
Exec=candel-desktop
Icon=candel
Terminal=false
Categories=Finance;Office;
EOF
desktop-file-validate "$app/usr/share/applications/candel.desktop"
dpkg-deb --root-owner-group --build "$app" "$root/Candel-linux-amd64.deb"
dpkg-deb -I "$root/Candel-linux-amd64.deb" > "$work/package-info.txt"
grep -q -F "Version: $version" "$work/package-info.txt"
"$app/usr/bin/candel" --version | grep -Fx "candel $version"
cp -R "$app" AppDir
# Remove only the staging copy's package-control files, never system paths.
rm -r AppDir/DEBIAN
cp "$app/usr/share/applications/candel.desktop" AppDir/candel.desktop
cp "$app/usr/share/icons/hicolor/512x512/apps/candel.png" AppDir/candel.png
ln -s candel.png AppDir/.DirIcon
cat > AppDir/AppRun <<'EOF'
#!/bin/sh
set -eu
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/candel-desktop" "$@"
EOF
chmod +x AppDir/AppRun
# Pin both tool AND runtime: the tool otherwise downloads an unpinned runtime.
fetch() { curl --fail --location --proto '=https' --proto-redir '=https' --silent --show-error --retry 2 -o "$2" "$1"; }
fetch https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage appimagetool
fetch https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 runtime-x86_64
echo 'ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0  appimagetool' | sha256sum --strict -c -
echo '2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  runtime-x86_64' | sha256sum --strict -c -
chmod +x appimagetool
ARCH=x86_64 ./appimagetool --appimage-extract-and-run --runtime-file "$work/runtime-x86_64" AppDir "$root/Candel-linux-x86_64.AppImage"
chmod +x "$root/Candel-linux-x86_64.AppImage"
"$root/Candel-linux-x86_64.AppImage" --appimage-extract >/dev/null
test -x squashfs-root/usr/bin/candel-desktop
squashfs-root/usr/bin/candel --version | grep -Fx "candel $version"
