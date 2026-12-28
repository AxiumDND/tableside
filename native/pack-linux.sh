#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"

# GitHub Actions sets a missing secret to an empty string. cargo-packager then
# tries to sign with that empty key and fails with "Missing comment in secret key".
if [ -z "${CARGO_PACKAGER_SIGN_PRIVATE_KEY:-}" ]; then
  unset CARGO_PACKAGER_SIGN_PRIVATE_KEY
  unset CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD
fi

chmod_cached_apprun() {
  local cache_dir="${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage"
  if [ -d "$cache_dir" ]; then
    find "$cache_dir" -name 'AppRun*' -type f -exec chmod a+rx {} +
  fi
}

pack_one() {
  local app_dir="$1"
  (
    cd "$root/$app_dir"
    cargo packager --release -f deb
    chmod_cached_apprun
    if ! cargo packager --release -f appimage; then
      # linuxdeploy copies a cached AppRun that is not executable by other users.
      chmod_cached_apprun
      if compgen -G "dist/.cargo-packager/appimage/*.AppDir/AppRun" > /dev/null; then
        chmod -R a+rX dist/.cargo-packager/appimage/*.AppDir
        chmod a+rx dist/.cargo-packager/appimage/*.AppDir/AppRun
      fi
      cargo packager --release -f appimage
    fi
    test -n "$(compgen -G 'dist/*.deb')"
    test -n "$(compgen -G 'dist/*.AppImage')"
  )
}

node "$root/ffmpeg/fetch.mjs"
pack_one apps/tableside
pack_one apps/tableside-player
node "$root/ffmpeg/verify-packages.mjs"
