# Tableside native rewrite

This folder is the in-progress native Rust rewrite of Tableside. The Electron app in the repo root stays frozen except for fixes required by this work.

## Apps

| Binary | Role |
| --- | --- |
| `Tableside` | DM console, local player TV, house host |
| `Tableside-Player` | Downloadable player client with a first-party D&D Beyond pane |

Windows and Linux are the release targets. Campaign Tome is the icon for these packages only.

## Develop

```bash
# Linux packages needed to build the Beyond pane
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libasound2-dev

cd native
cargo test --workspace
cargo run -p tableside
TABLESIDE_FORCE_PLAYER=1 cargo run -p tableside
cargo run -p tableside-player
```

User data stays in `%APPDATA%\Tableside` and `~/.config/Tableside`. The player client uses `Tableside Player` beside that folder so the Beyond cookie jar is separate.

`TABLESIDE_USER_DATA` and `TABLESIDE_PLAYER_DATA` override those folders. Share table listens on port 443, and the table link is `https://<host>/t/<code>`. `TABLESIDE_PORT` can override that port for a local check. The player client trusts the house certificate on the DM PC.

Local TV video playback uses `ffmpeg` on the DM PC. Packages are built with `cargo packager` from `native/apps/tableside` and `native/apps/tableside-player`. On Linux, `bash native/pack-linux.sh` builds the `.deb` and AppImage packages. Windows builds NSIS installers. Electron stays the installed table app until a cutover release.

The updater embeds the public key in `native/updater.pub`. Signed updates need `CARGO_PACKAGER_SIGN_PRIVATE_KEY` and `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD` in GitHub Actions secrets. Local and pull-request packaging skips signing if the private key is absent. Tagged releases from `v1.9.0` onward require signing and fail if any package or signature is missing or does not match the embedded public key. The DM app and the player client both check GitHub Latest for a newer native release of the same version. If a newer signed package is listed, each app asks before installing. Nothing downloads until Install. An unsigned update is refused. The private key is not stored in the repository.

## Contracts kept

- Existing campaign folders open without conversion
- Electron `settings.json` can restore the last campaign folder and last open note when those paths still exist
- `vtt-table.json` seats keep the same username and password (`scrypt$` hashes)
- Table mode does not listen
- Internet play listens on port 443
- The player client trusts the house certificate; it does not accept every certificate
- The player client talks to `/api/gate`, `/api/register`, `/api/login`, `/api/table`, assets, and token moves
- After this rewrite ships, a browser opening the table link only explains how to download the player client

## DM console management

The native DM console includes Help & settings, recent campaigns, file creation from templates, file import and organization, full-text campaign search, and system-specific Lookup with additional books. The keyboard shortcuts are listed under **Settings → Keyboard shortcuts**.

The bundled templates and reference data in `native/crates/tableside-core/data/console.json` are generated from the original app with `node scripts/export-native-console.mjs`.
