#!/usr/bin/env bash
# Run only on a disposable Linux CI runner: this installs and removes system packages.
set -euo pipefail

if [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "This integration test is intended for a disposable GitHub Actions runner." >&2
  exit 1
fi

root="$(cd "$(dirname "$0")/../../../.." && pwd)"
shopt -s nullglob
dm=("$root"/native/apps/tableside/dist/Tableside_*.deb)
player=("$root"/native/apps/tableside-player/dist/Tableside-Player_*.deb)
test "${#dm[@]}" -eq 1
test "${#player[@]}" -eq 1

temp="$(mktemp -d)"
trap 'rm -rf "$temp"' EXIT
curl -fsSL -o "$temp/electron.deb" \
  https://github.com/AxiumDND/tableside/releases/download/v1.8.44/Tableside-1.8.44.deb

mkdir -p "$HOME/.config/Tableside" "$temp/campaign"
printf '{"campaignFolder":"%s"}\n' "$temp/campaign" > "$HOME/.config/Tableside/settings.json"
printf '{"name":"Migration test"}\n' > "$temp/campaign/campaign.json"
cp "$HOME/.config/Tableside/settings.json" "$temp/settings.json"

sudo dpkg --force-depends -i "$temp/electron.deb"
test -f /opt/Tableside/resources/app.asar
sudo mkdir -p /opt/Tableside/my-campaign
echo 'preserved campaign' | sudo tee /opt/Tableside/my-campaign/campaign.json >/dev/null

sudo dpkg --force-depends -i "${player[0]}"
test -f /opt/Tableside/resources/app.asar

sudo dpkg --force-depends -i "${dm[0]}"
test ! -e /opt/Tableside/Tableside
test ! -e /opt/Tableside/resources/app.asar
test ! -e /usr/share/applications/tableside.desktop
test -f /usr/bin/Tableside
test ! -L /usr/bin/Tableside
test "$(cat /opt/Tableside/my-campaign/campaign.json)" = 'preserved campaign'
cmp "$HOME/.config/Tableside/settings.json" "$temp/settings.json"
test -f "$temp/campaign/campaign.json"

sudo dpkg --force-depends -i "${player[0]}"
test -f /usr/bin/Tableside
sudo dpkg --force-depends -i "${dm[0]}"
test -f /usr/bin/Tableside

for app in Tableside Tableside-Player; do
  bundle="/usr/lib/$app/ffmpeg"
  test -x "$bundle/ffmpeg"
  test -f "$bundle/NOTICE.txt"
  test -f "$bundle/LGPL-3.0.txt"
  test -f "$bundle/GPL-3.0.txt"
  env PATH= "$bundle/ffmpeg" -hide_banner -version > /dev/null
done

echo "Linux migration integration test passed."
