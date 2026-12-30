# Development

User-facing how-to: [GUIDE.md](GUIDE.md).

Tableside is an Electron + React + TypeScript app built with [electron-vite](https://electron-vite.org/).

## Requirements

- Node.js 22+ (CI uses 22)
- npm
- Packaged installers: Windows (`npm run dist` / `npm run dist:win`) or Linux (`npm run dist:linux`). `dev` / `build` / `start` work on any platform for development

## Scripts

| Command | What it does |
| --- | --- |
| `npm install` | Install dependencies |
| `npm run dev` | Hot-reload Electron app (DM + player windows) |
| `npm run build` | Compile main, preload, and renderer into `out/` |
| `npm test` | Run Vitest unit tests (parsers, combat helpers) |
| `npm run test:e2e` | Build then Playwright smoke against Electron (`e2e/`). Sets `TABLESIDE_E2E=1` so profiles stay hermetic |
| `npm start` | Run the built app (`electron .`) |
| `npm run preview` | electron-vite preview |
| `npm run dist` / `npm run dist:win` | Build + Windows NSIS installer in `dist/` (run on Windows or in the Windows release job) |
| `npm run dist:linux` | Build + Linux AppImage and `.deb` in `dist/` (run on Linux) |
| `npm run fetch-srd` | Refresh bundled SRD JSON from the [Open5e](https://api.open5e.com/) `srd-2024` document |

Typical loop:

```bash
npm install
npm run dev
```

Or build then run:

```bash
npm run build
npm start
```

### Linux / cloud display notes

Electron needs a display. In Cursor Cloud / headless VMs a VNC X server is often on `DISPLAY=:1`:

```bash
export DISPLAY=:1
npm run dev
# or: npm start
```

For CI-style headless runs without VNC: `xvfb-run -a npm run test:e2e` (or wrap `npm start`). Expected noise on software rendering: dbus “Failed to connect to the bus” and GPU process exit — non-fatal.

On a single monitor (including VNC), you normally see only the DM console. The player window goes fullscreen on a second display when one exists. Use `TABLESIDE_FORCE_PLAYER=1` for a windowed player view on the primary display while developing overlays.

User data on Linux lives under `~/.config/Tableside` (first launch copies the Greystead sample there).

Do **not** casually run `npm run dist` (Windows NSIS) on a Linux cloud VM — use `npm run dist:linux` for AppImage / `.deb` instead.
## Layout

```
src/
  main/           Electron main process (windows, IPC, campaign modules, Additional Books)
  preload/        Context bridge API for the renderer
  renderer/       React UI (DM console + player view)
    src/
      components/ UI pieces (combat, notes, lookup, …)
      lib/        Parsing, combat helpers, SRD/book search
      data/       Bundled game system data
        srd/      D&D 5e SRD 5.2.1 snapshot (do not edit by hand — use fetch-srd)
        pf2e/     Pathfinder 2e lookup data
        v5/       Vampire 5th Edition lookup data
      windows/    DmApp / PlayerApp entry points
      hooks/      React hooks (player playback, campaign state, etc.)
  shared/         Types, campaign layout, sheet templates (main + renderer)
examples/
  greystead/      Only sample — first launch, Sample button, and installer extraResource
scripts/
  fetch-srd.mjs   Open5e → src/renderer/src/data/srd
  convert-srd-portraits.mjs / convert-srd-items.mjs / convert-srd-schools.mjs
Additional Books/ Optional local book text for Lookup (not shipped)
docs/             Authoring and contributor docs
```

## Two windows

- **DM window** — campaign tree, notes, combat, dice, Lookup
- **Player window** — fullscreen image (and optional initiative overlay) on the second display when available. `TABLESIDE_FORCE_PLAYER=1` opens a windowed player view on the primary display so you can demo TV overlays without a second monitor.

Main process entry is `src/main/index.ts` (windows + app lifecycle). IPC handlers live in `registerAppIpc.ts`, `registerPlayerIpc.ts`, `registerMixerIpc.ts`, `registerCampaignIpc.ts`, and `registerVttIpc.ts`. Sample campaign copy lives in `src/main/sampleCampaign.ts`; folder load/tree/templates in `src/main/campaignFolder.ts`; note/file mutations in `src/main/campaignNotes.ts`; mixer/library in `src/main/campaignMixer.ts`; player window/state in `src/main/playerOutput.ts`; settings/folders in `src/main/appSettings.ts`; VTT password accounts and the local HTTPS player site in `src/main/vttAccounts.ts` and `src/main/vttTable.ts`. Shared campaign folder rules live in `src/shared/campaignLayout.ts`. Account hashes live in Electron user data (`vtt-table.json`), not in the campaign folder.

## Campaign I/O

Campaigns are plain folders on disk. The app:

- Watches / reloads markdown and images from the open folder
- Hides `campaign.json` and `combat.json` in the tree
- Skips `.obsidian`, `.git`, `Additional Books`, and similar noise directories
- Copies **Sample** (Greystead) into user data so edits do not write back to the repo / install bundle. First launch with no usable `campaignFolder` opens that copy.

See [CAMPAIGN.md](CAMPAIGN.md) for the folder contract authors rely on.

## SRD data

Bundled search data is under `src/renderer/src/data/srd/`. Re-fetch with:

```bash
npm run fetch-srd
```

That hits the Open5e API (network required for the script only). The app itself does not need internet at the table. Attribution: [ATTRIBUTION.md](../ATTRIBUTION.md).

## Optional book lookup

Format and placement of personal PHB/DMG text files: [Additional Books/README.md](../Additional%20Books/README.md). The main process also writes a short `README.txt` into `%APPDATA%\Tableside\Additional Books` when that folder is created.

## CI

[`.github/workflows/build.yml`](../.github/workflows/build.yml) on pushes and pull requests to `main`:

- `build` on `windows-latest`: `npm ci`, `npm test`, `npm run build`
- `checks` on `ubuntu-latest`: lint, typecheck, tests, then `xvfb-run` e2e (the same gate a tag must pass)

Scripts that shell out to `tsc` / `vitest` / `playwright` use `node ./node_modules/...` so paths with `&` (for example `D&D gaming`) do not break `cmd.exe` on Windows.

Hermetic Electron smoke: `npm run test:e2e` (builds first). The suite sets `TABLESIDE_E2E=1` so `migrateLegacyUserData` does not copy a real `%APPDATA%\table-dm` profile into the temp userData dir.

[`.github/workflows/release.yml`](../.github/workflows/release.yml) publishes a GitHub **Pre-release** when you push a `v*` tag (for example `git tag v1.2.0 && git push origin v1.2.0`). It is not marked Latest. The Ubuntu `checks` job is the same lint / typecheck / test / e2e sequence as pull requests; the Windows and Linux package jobs wait for it, then a `publish` job attaches both platforms’ artifacts so a tag cannot ship what PR CI would have blocked. The release must include Windows `latest.yml` (and the `.exe`) so installed Windows copies can check for updates; Linux ships `latest-linux.yml` alongside the AppImage / `.deb` for the same reason.

Tags from `v1.9.0` onward publish only the native DM and player client. The tag must match the version in `native/Cargo.toml` and both `Packager.toml` files. The workflow builds Windows NSIS installers and Linux `.deb` and AppImage packages for both apps, and uploads each package with its `.sig` file. It stops before building if `CARGO_PACKAGER_SIGN_PRIVATE_KEY` is missing. Before uploading and again before publishing, `scripts/native-release.mjs` checks that all six packages exist and that their signatures match `native/updater.pub`. The promotion workflow repeats this check before marking a native release Latest. Tags before `v1.9.0` use the Electron build described above. Every native release also includes `latest.yml` and `latest-linux.yml` from [`.github/legacy-electron`](../.github/legacy-electron). These direct Electron versions older than v1.8.44 to the published v1.8.44 Electron installers; after installing that version, users can update to the native app.

Installed copies on the default **stable** channel only see the GitHub release marked Latest. Help → Updates → **Include test (beta) updates** also offers Pre-releases. When a tagged build is ready for tables, run [Promote release](../.github/workflows/promote-release.yml) (`workflow_dispatch`, input `tag` such as `v1.8.18`) or `gh release edit v1.8.18 --prerelease=false --latest`. That flips the same tag — no rebuild. Leave the previous Latest in place until you promote.

The last Electron build also looks for a native Tableside release whose assets are named like `Tableside_1.9.0_x64-setup.exe`, `Tableside_1.9.0_amd64.deb`, and `Tableside_1.9.0_x86_64.AppImage`. If that release is newer, Check for updates offers to download the matching package and open the installer. Older Electron copies still need this last Electron update first, because they only read `latest.yml` / `latest-linux.yml`. Do not mark a native release Latest until tables have that last Electron build.

## Packaging notes

`electron-builder` ships `examples/greystead` as the only campaign extra resource, plus `srd-portraits`, `srd-items`, `srd-schools`, `stock-art`, `npc-portraits`, and `dice-sfx`. Product name is **Tableside** (`com.tabledm.app`).

- **Windows:** `npm run dist` writes `dist/Tableside-Setup-<version>.exe` (per-user NSIS: Start Menu + desktop shortcuts, custom icon). Window and installer icons live in `resources/icon.ico` (regenerate with `node scripts/make-app-icon.mjs` from `scripts/campaign-tome-master.png`). First launch copies `%APPDATA%\table-dm` settings/books/samples into `%APPDATA%\Tableside` if needed. The installer is **not code-signed**.
- **Linux:** `npm run dist:linux` writes `dist/Tableside-<version>.AppImage` and `dist/Tableside-<version>.deb` (icon from `resources/icon.png`). Same dual-window table flow as Windows. Packages are **unsigned**. Running an AppImage may need FUSE / `libfuse2` on some distros (`chmod +x` then execute, or install the `.deb`). User data: `~/.config/Tableside`. macOS packaging is not wired yet.
## Where behavior lives

| Concern | Start here |
| --- | --- |
| Window creation, app lifecycle | `src/main/index.ts` |
| App / settings IPC | `src/main/registerAppIpc.ts` |
| Player TV IPC | `src/main/registerPlayerIpc.ts` |
| Mixer IPC | `src/main/registerMixerIpc.ts` |
| Campaign / books IPC | `src/main/registerCampaignIpc.ts` |
| Sample campaign copy / refresh | `src/main/sampleCampaign.ts` |
| Campaign folder load / tree / templates | `src/main/campaignFolder.ts` |
| Note create / duplicate / art / delete | `src/main/campaignNotes.ts` |
| Book text library and parsing | `src/main/bookLibrary.ts` |
| Shared image extension set | `src/shared/imageExt.ts` |
| Campaign audio mixer / library | `src/main/campaignMixer.ts` |
| Player window / display / state | `src/main/playerOutput.ts` |
| Web sheet window (external browser sheets) | `src/main/webSheetWindow.ts` |
| App settings / folders / migrate | `src/main/appSettings.ts` |
| GitHub update check | `src/main/appUpdater.ts` |
| Spellcheck dictionary customization | `src/main/spellcheck.ts` |
| `tabledm://` media protocol | `src/main/mediaAssets.ts` |
| Guide path conversion utilities | `src/main/convertGuide.ts` |
| Preload bridge (`window.tabledm`) | `src/preload/index.ts` |
| DM UI shell | `src/renderer/src/windows/DmApp.tsx` |
| DM player playback orchestration | `src/renderer/src/hooks/usePlayerPlayback.ts` |
| Session notes panel | `src/renderer/src/components/SessionNotes.tsx` |
| Session note chrome | `SessionNotesHeader.tsx`, `SessionNotesEditor.tsx`, `SessionNotesPreview.tsx`, `SessionNotesDiscardDialog.tsx` |
| Session note markdown / callouts | `src/renderer/src/components/SessionNoteMarkdown.tsx` |
| Session note dispatch / sections / routing | `sessionNoteDispatch.tsx`, `sessionNoteSections.tsx`, `sessionNoteCallouts.tsx` |
| Session note view flags / headings / encounters | `src/renderer/src/lib/sessionNoteView.ts`, `noteHeadings.ts`, `sessionNoteEncounter.ts` |
| Map board (state / stage) | `src/renderer/src/components/MapView.tsx` |
| Map helpers / toolbars | `src/renderer/src/components/MapViewHelpers.ts`, `MapViewPanels.tsx` |
| Player fullscreen view | `src/renderer/src/windows/PlayerApp.tsx` |
| Night-sheet / combatant parsing | `src/renderer/src/lib/notes.ts` |
| Map note / fog / camera | `src/renderer/src/lib/mapNote.ts`, `mapFog.ts`, `mapCamera.ts` |
| Statblock YAML | `src/renderer/src/lib/statblock.ts` |
| SRD search index | `src/renderer/src/lib/srd.ts` + `data/srd/` |
| Book text parse | `src/renderer/src/lib/bookParse.ts`, `src/main/bookLibrary.ts` |
| Sheet templates | `src/shared/sheetTemplates.ts` |
| Folder aliases / hidden files | `src/shared/campaignLayout.ts` |

Author-facing contracts: [CAMPAIGN.md](CAMPAIGN.md), [MARKDOWN.md](MARKDOWN.md), [TABLE.md](TABLE.md), [RECIPES.md](RECIPES.md). In-app Help is the table-side version of TABLE + RECIPES (`src/renderer/src/components/HelpPanel.tsx`).

## Scripts notes

- `scripts/fetch-srd.mjs` — network required; writes JSON under `src/renderer/src/data/srd/`. Commit the refreshed JSON if the SRD snapshot should update for everyone.

## Docs maintenance

When you change parsing or UI that authors rely on (combatant lines, callouts, templates, Lookup chips), update the matching doc in the same PR. Prefer examples copied from Greystead over abstract prose.
