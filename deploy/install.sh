#!/bin/sh
# Candel - Copyright (C) 2026 MahanYTT, AGPL-3.0-or-later.
# Installs verified artifacts from one published release; never models a different architecture as compatible.
set -eu
umask 077
tag=${CANDEL_VERSION:-v6.1.0}
repo=${CANDEL_REPO:-MahanYTT/candel}
component=${CANDEL_COMPONENT:-auto}
dry=0
die() { printf '%s\n' "Candel: $*" >&2; exit 1; }
log() { printf '%s\n' "$*"; }
usage() {
  cat <<'HELP'
Candel release installer
  sh install.sh --dry-run          show the plan; no writes, downloads or installs
  sh install.sh                   install a published release for this OS and CPU

CANDEL_COMPONENT: auto | desktop | daemon | all
CANDEL_VERSION: immutable release tag, default v6.1.0
CANDEL_INSTALL_DIR: absolute bin directory; default ~/.local/bin, or /usr/local/bin as root
CANDEL_APPS_DIR: optional absolute macOS application directory
This installer never starts Candel. A release artifact is not a build of an untagged checkout.
HELP
}
for arg do
  case "$arg" in --help|-h) usage; exit 0;; --dry-run) dry=1;; *) die "unknown argument: $arg";; esac
done
case "$tag" in ''|*[!0-9.v]*) die 'expected a release tag in vMAJOR.MINOR.PATCH form';; esac
printf '%s\n' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' || die 'invalid release tag'
printf '%s\n' "$repo" | grep -Eq '^[A-Za-z0-9_-]+/[A-Za-z0-9_.-]+$' || die 'invalid repository name'
case "$component" in auto|all|desktop|daemon) :;; *) die 'CANDEL_COMPONENT must be auto, all, desktop or daemon';; esac
os=$(uname -s); raw=$(uname -m)
case "$raw" in x86_64|amd64) arch=x86_64;; aarch64|arm64) arch=aarch64;; *) die "unsupported architecture: $raw";; esac
want_desktop=0; want_daemon=0
case "$os" in
  Darwin)
    [ "$arch" = aarch64 ] || die 'No Intel macOS desktop artifact is published. An arm64 DMG cannot run on an Intel Mac.'
    case "$component" in daemon|all) die 'No macOS daemon artifact is published; request desktop or build from source.';; esac
    want_desktop=1;;
  Linux)
    case "$component" in
      auto) want_daemon=1; if [ "$arch" = x86_64 ] && { [ -n "${DISPLAY:-}" ] || [ -n "${WAYLAND_DISPLAY:-}" ]; }; then want_desktop=1; fi;;
      desktop) want_desktop=1;; daemon) want_daemon=1;; all) want_daemon=1;want_desktop=1;;
    esac
    if [ "$want_desktop" = 1 ] && [ "$arch" != x86_64 ]; then die 'No Linux ARM desktop artifact is published. Request daemon explicitly or build the desktop from source.'; fi;;
  *) die "unsupported OS: $os; check the official release assets";;
esac
if [ -n "${CANDEL_INSTALL_DIR:-}" ]; then bindir=$CANDEL_INSTALL_DIR
elif [ "$(id -u)" -eq 0 ]; then bindir=/usr/local/bin
else bindir=${HOME:?HOME required}/.local/bin; fi
case "$bindir" in /|' '|'') die 'invalid bin directory';; /*) :;; *) die 'bin directory must be absolute';; esac
case "$os" in Darwin)
    if [ -n "${CANDEL_APPS_DIR:-}" ];then appdir=$CANDEL_APPS_DIR
    elif [ -w /Applications ];then appdir=/Applications;else appdir=${HOME:?HOME required}/Applications;fi
    case "$appdir" in /|'') die 'invalid application directory';; /*) :;; *) die 'application directory must be absolute';; esac;;
esac
release="https://github.com/$repo/releases/download/$tag"
log "Candel $tag ($os/$arch): desktop=$want_desktop daemon=$want_daemon; destination $bindir"
log "Source: $release; verification: exact artifact entry in SHA256SUMS.txt"
if [ "$dry" = 1 ]; then log 'Dry run only. No files written.';exit 0;fi

fetch() {
  if command -v curl >/dev/null 2>&1;then curl --proto '=https' --proto-redir '=https' --fail --location --silent --show-error --retry 2 --connect-timeout 10 --max-time 240 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1;then wget --https-only --timeout=30 --tries=2 -q -O "$2" "$1"
  else die 'curl or wget is required';fi
}
digest() {
  if command -v sha256sum >/dev/null 2>&1;then sha256sum "$1" | awk '{print tolower($1)}'
  elif command -v shasum >/dev/null 2>&1;then shasum -a 256 "$1" | awk '{print tolower($1)}'
  elif command -v openssl >/dev/null 2>&1;then openssl dgst -sha256 "$1" | awk '{print tolower($NF)}'
  else die 'SHA-256 tool unavailable';fi
}
# All working directories are allocated by mktemp. Never recursively remove an
# existing installation, an application chosen by the user, or the bin directory.
work=$(mktemp -d "${TMPDIR:-/tmp}/candel-fetch.XXXXXXXX") || die 'cannot allocate temporary directory'
stage=''; appstage=''; mnt=''; installing=0; app_installed=0
cleanup() {
  rc=$?
  trap - 0 HUP INT TERM
  if [ "$rc" -ne 0 ] && [ "$installing" = 1 ] && [ -n "$stage" ];then
    for name in candel candel-daemon candel-desktop;do
      if [ -f "$stage/installed-$name" ];then rm -f "$bindir/$name";fi
      if [ -e "$stage/old-$name" ] || [ -L "$stage/old-$name" ];then mv "$stage/old-$name" "$bindir/$name" || { log "Recovery required: $stage/old-$name";stage='';break; };fi
    done
    if [ "$app_installed" = 1 ] && [ -n "$appstage" ] && [ -d "$appdir/Candel.app" ];then
      if ! mv "$appdir/Candel.app" "$appstage/rejected.app";then log "Recovery required: $appstage";appstage='';fi
    fi
    if [ -n "$appstage" ] && [ -d "$appstage/old.app" ]; then mv "$appstage/old.app" "$appdir/Candel.app" || { log "Recovery required: $appstage";appstage=''; };fi
  fi
  if [ -n "$mnt" ];then hdiutil detach "$mnt" -quiet >/dev/null 2>&1 || { log "Could not detach $mnt; preserving staging directory.";work=''; };fi
  [ -z "$stage" ] || rm -rf "$stage"
  [ -z "$appstage" ] || rm -rf "$appstage"
  [ -z "$work" ] || rm -rf "$work"
  exit "$rc"
}
trap cleanup 0
trap 'exit 130' HUP INT TERM
fetch "$release/SHA256SUMS.txt" "$work/sums" || die 'could not download release checksum manifest'
verified() {
  artifact=$1
  expected=$(awk -v name="$artifact" '{n=$2;sub(/^\*/,"",n);sub(/^\.\//,"",n);if(n==name){count++;sum=tolower($1)}} END{if(count==1)print sum}' "$work/sums")
  [ "${#expected}" = 64 ] || die "missing, malformed or duplicate checksum for $artifact"
  case "$expected" in *[!0-9a-f]*) die "malformed checksum for $artifact";;esac
  fetch "$release/$artifact" "$work/$artifact" || die "download failed: $artifact"
  [ -s "$work/$artifact" ] && [ "$(digest "$work/$artifact")" = "$expected" ] || die "checksum mismatch or empty asset: $artifact"
}
extract_member() {
  archive=$1; member=$2; out=$3
  entry=$(awk -v wanted="$member" '{key=$0;sub(/^\.\//,"",key);if(key==wanted){n++;entry=$0}}END{if(n==1)print entry}' "$work/names")
  [ -n "$entry" ] || die "archive must contain exactly one $member"
  tar -xOzf "$archive" "$entry" > "$out" || die "cannot read $member from archive"
  [ -s "$out" ] || die "empty archive member: $member"
}
names=''
if [ "$want_daemon" = 1 ];then
  asset="candel-daemon-$tag-linux-$arch.tar.gz";verified "$asset";tar -tzf "$work/$asset" > "$work/names" || die 'invalid daemon archive'
  for name in candel-daemon candel;do extract_member "$work/$asset" "$name" "$work/$name";done
  names='candel-daemon candel'
fi
if [ "$want_desktop" = 1 ] && [ "$os" = Linux ];then
  asset=Candel-linux-x86_64.AppImage;verified "$asset";mv "$work/$asset" "$work/candel-desktop";names="$names candel-desktop"
fi
if [ "$os" = Darwin ];then
  asset=Candel-macos-aarch64.dmg;verified "$asset";mkdir "$work/mount";hdiutil attach "$work/$asset" -nobrowse -readonly -mountpoint "$work/mount" -quiet
  mnt="$work/mount"; bundle="$mnt/Candel.app"
  [ -d "$bundle" ] && [ ! -L "$bundle" ] && [ -x "$bundle/Contents/MacOS/candel-desktop" ] && [ -x "$bundle/Contents/MacOS/candel" ] || die 'DMG has no complete Candel application'
  mkdir -p "$appdir";appstage=$(mktemp -d "$appdir/.candel-install.XXXXXXXX") || die 'cannot stage the application'
  ditto "$bundle" "$appstage/new.app"
  if [ -e "$appdir/Candel.app" ] || [ -L "$appdir/Candel.app" ];then
    [ -d "$appdir/Candel.app" ] && [ ! -L "$appdir/Candel.app" ] && [ -x "$appdir/Candel.app/Contents/MacOS/candel-desktop" ] || die 'an unrelated application exists at the target'
  fi
  names='candel candel-desktop'
fi
mkdir -p "$bindir";stage=$(mktemp -d "$bindir/.candel-install.XXXXXXXX") || die 'cannot stage binary files'
for name in $names;do
  dest="$bindir/$name"
  if [ "$os" = Darwin ];then
    link="$appdir/Candel.app/Contents/MacOS/$name"
    if [ -e "$dest" ] || [ -L "$dest" ];then [ -L "$dest" ] && [ "$(readlink "$dest")" = "$link" ] || die "existing non-Candel file at $dest";fi
    ln -s "$link" "$stage/$name"
  else
    [ ! -L "$dest" ] && { [ ! -e "$dest" ] || [ -f "$dest" ]; } || die "refusing to overwrite an unrelated link or directory at $dest"
    install -m 0755 "$work/$name" "$stage/$name"
  fi
done
installing=1
if [ "$os" = Darwin ];then
  if [ -d "$appdir/Candel.app" ];then mv "$appdir/Candel.app" "$appstage/old.app";fi
  app_installed=1
  mv "$appstage/new.app" "$appdir/Candel.app"
fi
for name in $names;do
  if [ -e "$bindir/$name" ] || [ -L "$bindir/$name" ];then mv "$bindir/$name" "$stage/old-$name";fi
  : > "$stage/installed-$name"
  mv "$stage/$name" "$bindir/$name" || die "unable to install $name"
done
installing=0
log "Installed Candel $tag: $names"
log 'No Candel application, service or broker was started.'
