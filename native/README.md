# Tableside native rewrite

This folder is the in-progress native Rust rewrite of Tableside. The Electron app in the repo root stays frozen except for fixes required by this work.

## Apps

| Binary | Role |
| --- | --- |
| `Tableside` | DM console, local player TV, house host |
| `Tableside-Player` | Downloadable player client with a first-party D&D Beyond pane |

Windows and Linux are the release targets. Campaign Tome is the icon for these packages only.

## Editing notes in the DM console

Open a note and choose **Edit** to edit its blocks within the rendered note. You can also hover over a rendered block and choose **Edit block**. Each block can be edited, moved, duplicated, or deleted, and new blocks can be inserted above or below it. Character sheets, statblocks, and treasure have dedicated forms. **Markdown** edits the whole note, and **Preview** shows the unsaved result. Use **Undo** and **Redo** to reverse changes, then **Save** to write the note or **Cancel** to discard the edits. Switching notes or campaigns and closing the app also save unsaved edits. If saving fails, the app keeps the edits open.

The DM console automatically reloads campaign files that change outside Tableside. If the open note changes on disk while it has unsaved edits, choose whether to load the disk version or keep your edits.

## Previews and media

**Players see** in the DM library shows the full player scene, including maps, fog, tokens, scenes, and overlays. **Hide** collapses that preview; **Views → Preview** or **Show** on the library heading brings it back. Open a campaign PDF to read and zoom its pages, or open an audio file to preview it locally without changing the table mixer. SVG images are supported in notes, portraits, maps, and the player displays.

The built-in audio decoder also plays WebM Vorbis and Opus audio, Ogg Opus, and ALAC, and extracts supported video soundtracks, without requiring FFmpeg.

## DM web sheets

Open a Party, NPC, or Bestiary sheet. The web icon stores a D&D Beyond character or monster link: click it to fill in an empty link, or to load a saved page in the DM web-sheet pane. Right-click the icon to edit or remove a saved link. **Show note** returns to the note. Scene controls stay on the note toolbar while the web sheet is open. The Files tree uses a different icon for PC, NPC, monster, map, and note files.

In D&D campaigns, **New shop** saves the chosen shop type and generates stock and services. Opening crawls, campfire chronicles, galleries, videos, phone calls, and hyperspace jumps have forms for choosing callers, importing media, and reordering slides. Older Party and NPCs folders keep their JSON character files, root Equipment or Magic Items folders are used as Gear, and notes show unfenced `layout: Basic 5e Layout` statblocks.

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

Table links use this PC's local network address by default. In **VTT mode**, enter a hostname or IP address under **Public host** and choose **Save host** to use it for internet play. The setting is saved on the DM PC. **Use automatic** clears it. `TABLESIDE_ADVERTISE_HOST` sets the default when no public host is saved.

Switching back to **Table mode** closes the listening port. Ending sharing clears kicks, so those players can sign in during the next session. Remote players open each map at the DM's current position and zoom, then can pan and zoom independently up to 8×.

Remote players drag their assigned token to move it and drag elsewhere on the map to pan. Fog hides tokens, pins, labels, and linked combatants from the local TV and remote players.

The Music panel restores the Electron mixer controls and reads and writes the same campaign `audio.json`. Music, ambience, and scene audio fade over five seconds. Local TV video playback uses the FFmpeg executable included with Tableside; the same executable extracts video sound and converts WebM audio. Press F11 on the local TV to toggle full screen. Packages are built with `cargo packager` from `native/apps/tableside` and `native/apps/tableside-player`. On Linux, `bash native/pack-linux.sh` builds the `.deb` and AppImage packages. Windows builds NSIS installers. Electron stays the installed table app until a cutover release.

The updater embeds the public key in `native/updater.pub`. Signed updates need `CARGO_PACKAGER_SIGN_PRIVATE_KEY` and `CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD` in GitHub Actions secrets. Local and pull-request packaging skips signing if the private key is absent. Tagged releases from `v1.9.0` onward require signing and fail if any package or signature is missing or does not match the embedded public key. By default, the DM app and the player client check GitHub Latest for a newer stable native release. **Include test (beta) updates**, under **Help & settings → Updates** in the DM app and in the player client's header, also offers GitHub Pre-releases. The DM app keeps the existing Electron `updateChannel` setting in `settings.json`; the player client stores its own choice. Turning beta updates off does not downgrade the app. If a newer signed package is listed, each app asks before installing. Nothing downloads until Install. Both channels refuse unsigned updates and packages with invalid signatures. Releases retain the compatibility manifests used by older Electron versions. The private key is not stored in the repository.

## Local TV dice

The local TV shows animated 3D dice. Choose a dice bag under **Help & settings → Settings → Dice → Dice bag**; the native app reads the same `diceLookPreset` setting as Electron. The downloadable player client does not display dice.

## Bundled FFmpeg

The Windows NSIS installers and Linux `.deb` and AppImage packages for both apps include FFmpeg, so video and audio playback do not require a separate installation. The bundled x86-64 build is FFmpeg 8.1 from FFmpeg-Builds, under the LGPL version 3 or later. Its license and source information are installed in the same `ffmpeg` resource directory as the FFmpeg executable.

Packaging requires Node.js 22 or later and downloads the build pinned in `native/ffmpeg/manifest.json` before creating and signing each package. The download and extracted executable are checked against SHA-256 hashes. For local development, run this from the repository root:

```bash
node native/ffmpeg/fetch.mjs
node --test native/ffmpeg/fetch.test.mjs
```

The downloaded files are ignored by Git. If the development bundle is absent, Tableside falls back to `ffmpeg` on PATH. To prepare a bundle offline, set `TABLESIDE_FFMPEG_ARCHIVE_DIR` to a directory containing the original archive named in the manifest; the same checksum checks apply. FFmpeg-Builds retains monthly builds for two years, so update the pinned monthly build before November 2028.

After packaging, `node native/ffmpeg/verify-packages.mjs` checks the finished packages without modifying them. On Windows this check requires 7-Zip.

## Upgrading from Electron

After installing the DM app, the Windows DM installer removes the Electron version identified by its electron-builder registration. It removes known application files and redirects shortcuts to the native app. User data, campaigns, and unrecognized or modified resource files are preserved. The Electron uninstaller is not run because it deletes the entire old installation directory, which can also contain books or campaigns. If removal fails, the native app remains installed and the next DM installation retries the removal.

The Linux DM `.deb` has the same package name as the Electron `.deb`, so the package manager replaces the old application and preserves files it does not own. Linux AppImages are standalone files; remove an old Electron AppImage manually if desired. Installing the player client does not remove either DM app.

The DM Windows installer uses `native/apps/tableside/installer/installer.nsi`, based on cargo-packager 0.11.8. When updating cargo-packager, update this template as well.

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

The native DM console includes Help & settings, recent campaigns, file creation from templates, file import and organization, full-text campaign search, and system-specific Lookup with additional books. The Files tree marks PC sheets, NPC sheets, monster sheets, maps, and notes with small icons. Party, NPC, and Bestiary notes that are not sheets stay notes. The keyboard shortcuts are listed under **Settings → Keyboard shortcuts**.

The bundled templates and reference data in `native/crates/tableside-core/data/console.json` are generated from the original app with `node scripts/export-native-console.mjs`.

The Improvise, NPC, and Links panels are inspector tabs, opened from Prep, Table, or the command palette. Their data in `native/crates/tableside-core/data/dm-tools.json` is generated with `node scripts/export-native-dm-tools.mjs`.

## Session strip and in-world calendar

The session strip below the DM console header shows party and NPC sheets, conditions, skills, and lookup. The in-world calendar lives in **Views → Calendar**. It reads and writes the same `Calendar/Calendar.md` note as Electron and supports Gregorian, Forgotten Realms, Greyhawk, and custom calendars. **Show sun on TV** displays only the light of day on the local TV and remote player client. Calendar presets and quick-reference data are generated with `node scripts/export-native-calendar.mjs`.
