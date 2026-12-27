#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")" && pwd)"
export APPIMAGE_EXTRACT_AND_RUN="${APPIMAGE_EXTRACT_AND_RUN:-1}"

pack_one() {
  local app_dir="$1"
  (
    cd "$root/$app_dir"
    cargo packager --release -f deb
    if ! cargo packager --release -f appimage; then
      # appimagetool rejects AppRun when group or other cannot execute it.
      chmod -R a+rX dist/.cargo-packager/appimage/*.AppDir
      chmod a+rx dist/.cargo-packager/appimage/*.AppDir/AppRun
      cargo packager --release -f appimage
    fi
    test -n "$(compgen -G 'dist/*.deb')"
    test -n "$(compgen -G 'dist/*.AppImage')"
  )
}

pack_one apps/tableside
pack_one apps/tableside-player
