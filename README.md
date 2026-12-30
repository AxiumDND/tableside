# Tableside

A local Windows app for running **in-person** games on a laptop at the table. Your laptop is the DM console. A second monitor (usually the TV) is a clean player view for maps and art — image only, plus an optional initiative overlay.

**Table-first, not a VTT.** Tableside is for people sitting together in the same room. It is not meant to be a full virtual tabletop for online play. There is no account, no cloud campaign sync, and no internet required once the app is installed. See [Releases](https://github.com/AxiumDND/tableside/releases) for the current version.

Tableside is a table app. It is not an official Wizards, Paizo, or Paradox product.

## System support & testing

**New campaign** can scaffold **D&D 5e**, **Pathfinder 2e**, or **Vampire 5th Edition**, and each ships a bundled lookup pack. In practice, day-to-day development and playtesting right now focus on **D&D 5e (2024 / SRD 5.2.1)** — Greystead, combat, treasure, Lookup, and the sample night sheets are exercised there first.

Pathfinder 2e and Vampire 5th are on the list for a proper pass later (sheet fields, combat overlay tags, lookup depth, and sample content). They should work for basic notes and folders, but treat them as early until those reviews land.

## Watch how to use it

About two minutes on the bundled **Greystead** one-shot: files, a game night sheet, a map, Combat, and Lookup.

[![How to use Tableside](docs/media/how-to-use.jpg)](docs/media/how-to-use.mp4)

[Watch the video](docs/media/how-to-use.mp4) (~2 min). GitHub’s README does not play MP4 files inline — click the picture or the link. Pause-and-read steps: **[docs/GUIDE.md](docs/GUIDE.md)**.

| Time | What you see |
| --- | --- |
| 0:03 | Map tools on Pale Well Caves |
| 0:19 | Open tonight’s game night sheet from Files |
| 0:38 | Read-aloud, combat, and treasure on the sheet |
| 0:58 | Combat roster, then back to the map |
| 1:18 | Show the map to the player TV |
| 1:33 | Lookup wolf in the offline system pack |

## Install (Windows)

**[Download the latest installer](https://github.com/AxiumDND/tableside/releases/latest)** — look for `Tableside-Setup-<version>.exe`. No account, no admin.

1. Run the installer. It is a per-user install: Start Menu + desktop shortcuts. You can pick the folder.
2. Open **Tableside** from the Start Menu.
3. First launch opens **Greystead — The Pale Well**, a level-1 one-shot. **Sample** loads that same folder.

Installed copies check GitHub at launch. By default they only offer the latest stable release. If a newer version exists, Tableside asks to install it. Nothing downloads until you press Install. Help → Updates has **Check for updates** and an **Include test (beta) updates** checkbox for Pre-releases. This last Electron build can also see a native Tableside release and open that installer. Offline, the app stays quiet.

### Windows SmartScreen

The installer is **not code-signed**. Windows will often block it the first time. That is expected, not a virus warning from a scan.

1. The blue box says **Windows protected your PC**.
2. Click **More info**.
3. Click **Run anyway**.

If you downloaded from this GitHub repo’s Releases page, that is the official file. There is no store listing and no paid certificate yet — a hobby app. After you run it once, Windows usually stops asking.

Uninstall from Windows Settings. Campaign folders on disk and `%APPDATA%\Tableside` stay put.

Older builds used `%APPDATA%\table-dm`. First launch copies settings and optional book files from there if they exist.

### Linux (experimental)

Tagged releases can also attach **`Tableside-<version>.AppImage`** and **`Tableside-<version>.deb`** (same dual-monitor flow; not code-signed). Prefer AppImage for a quick try (`chmod +x` then run; some distros need FUSE / `libfuse2`). Contributors: `npm run dist:linux` — see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## How to use

The video above is the first night. **[docs/GUIDE.md](docs/GUIDE.md)** is the same night written out: first launch, show a picture, run a map, start a fight, play music, play a sci-fi crawl, and look up rules.

1. Install, then **Sample** (Greystead) or **Campaign** → Open… / New…. **New campaign…** asks which system pack to use: **D&D 5e** (bundled SRD 5.2.1), **Pathfinder 2e** (small original core), or **Vampire 5th Edition**.
2. Click **Players see** to put the player window on the table TV.
3. Open a note, click a picture, **Show to players** (`Alt+S`). **Clear** (`Alt+X`) blanks the TV.
4. **Combat** loads a game night sheet’s combatants. **Music** plays your files from `Audio/`. The **Quick** bar holds Lookup (offline system pack), Prep (NPC, Links), Table (Dice, Timer, Improvise), Party, Conditions, and the in-world calendar.

## Who made this

I'm one person — a DM first, and only a basic coder. Tableside would not exist without AI as a pair programmer. I decide what the app should do at the table, and I review what goes into the repo. This is a hobby tool for in-person games, not a studio product. If you want something built by a full team, this isn't that. If you want something a single GM made so the laptop and the player TV just work, this is it.

Questions or thanks: [tableside.gm@gmail.com](mailto:tableside.gm@gmail.com). If it helped at your table, you can [buy me a coffee](https://ko-fi.com/tablesidegm).

## For Contributors

Want to help build Tableside? Start here:

1. **Setup**: Use **Node.js 22+**, then run `npm ci` to install dependencies
2. **Development**: Run `npm run dev` to launch the app with hot reload
3. **Before submitting**: Run `npm run typecheck`, `npm run lint`, and `npm test`
4. **Read the docs**:
   - **[CONTRIBUTING.md](CONTRIBUTING.md)** — pull request expectations and project scope
   - **[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)** — architecture, scripts, and where code lives
   - **[docs/ROADMAP.md](docs/ROADMAP.md)** — near-term direction and starter tasks

Small doc fixes and the ideas under [docs/ROADMAP.md](docs/ROADMAP.md#good-first-contributions) are the best first PRs. Keep the product **table-first**: laptop DM console + player TV in the same room.

### Code structure

- `src/main/` — Electron main process (windows, IPC, campaign files on disk)
- `src/preload/` — context bridge the renderer calls
- `src/renderer/` — React UI for the DM console and player view; bundled system packs are in `src/renderer/src/data/` (`srd`, `pf2e`, `v5`)
- `src/shared/` — types and campaign layout shared by main and the renderer
- `e2e/` — Playwright tests against the built app; Vitest units live next to the modules they cover
- `examples/greystead/` — the bundled sample campaign
- `docs/` — authoring and contributor docs; `scripts/` and `resources/` hold data-refresh scripts and shipped art, icons, and sounds

Architecture, scripts, and where behavior lives: **[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)**.

## Features

- Dual-window layout: DM console + fullscreen player display (close the TV window when you do not need it)
- Campaign folder of Markdown notes (Obsidian-friendly wikilinks and `![[images]]`)
- Campaign looks: Classic, Light, Sci-fi, Vampire, Cyberpunk, Digital rain (saved on the campaign)
- Click a map or portrait, then **Show to players** — 5 second fade-in on a black screen
- Map notes: zoom/pan, DM-only pins, tokens, fog of war — the TV follows crop, fog, and tokens
- Optional initiative overlay: order, whose turn, and pack tags (5e Bloodied / 0 HP; PF2e Dying / Wounded; V5 Health, Willpower, Hunger)
- Game night sheets: structured **combat** and **treasure** blocks (party auto-roster, Add combatant / Add item lookups that copy into Bestiary / Gear), per-block Edit, nested scenes
- Game night sheets pull Party / NPC / Bestiary sheets into initiative
- Music mixer: one mood playlist (Play / Pause / Skip / Stop, in order or shuffle, loops by default), one ambience bed, soundboard — your files, your output device
- Sci-fi opening crawl (`> [!crawl]`) and campfire chronicle (`[!legend]`) — write your own words; Play sends them to the TV
- Offline Lookup for the open campaign’s system pack (5e SRD; PF2e original core; V5 original procedures)
- Optional extra 5e lookup from your own book text files in `Additional Books/`
- Add a monster, spell, or gear item from Lookup into the campaign folder (treasure/combat pickers do the same without leaving the sheet)
- Help & settings: campaign look, currencies for treasure, layout, maps, combat overlay, Lookup chips, shortcuts
- Places, shops, factions, dice tray, file search (`Ctrl+F`), table hotkeys
- Installed copies check GitHub at launch and ask to install if a newer release exists

## Run from source

```bash
npm install
npm run dev
```

Two windows open. If you have a second monitor, the player window goes there fullscreen.

```bash
npm run build
npm start
```

```bash
npm run dist
```

Writes `dist/Tableside-Setup-<version>.exe` on Windows. On Linux, use `npm run dist:linux` for `Tableside-<version>.AppImage` and `.deb`. Pushing a `v*` tag builds Windows + Linux packages and attaches them as a GitHub Pre-release. Promote the tag to Latest when it should reach every table. Help → Updates → **Include test (beta) updates** is how later tags stay optional. Stable download stays [releases/latest](https://github.com/AxiumDND/tableside/releases/latest) (the newest promoted `Tableside-Setup-<version>.exe`).

`npm run fetch-srd` is only needed if you want to refresh the bundled SRD snapshot from the [Open5e API](https://api.open5e.com/) (`srd-2024`).

The bundled sample is **[examples/greystead](examples/greystead)**. Tableside copies it into your user data so combat and notes do not write back into the git repo or the install folder.

## Docs

| Doc | Audience |
| --- | --- |
| [docs/GUIDE.md](docs/GUIDE.md) | DMs — first night (video + written steps) |
| [docs/TABLE.md](docs/TABLE.md) | DMs — every console control |
| [docs/RECIPES.md](docs/RECIPES.md) | DMs — short workflows (combat, Lookup, music, crawl, maps) |
| [docs/CAMPAIGN.md](docs/CAMPAIGN.md) | DMs — folder layout, game night sheets, combatants, audio, images |
| [docs/AI-CAMPAIGN.md](docs/AI-CAMPAIGN.md) | Agents — convert a vault into Tableside folders and sheets |
| [docs/MARKDOWN.md](docs/MARKDOWN.md) | DMs — wikilinks, callouts, `statblock` fields |
| [Additional Books/README.md](Additional%20Books/README.md) | Optional PHB / DMG lookup file formats |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) | Contributors — scripts, architecture, CI |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Near-term direction and starter tasks |
| [docs/CAMPAIGN-MENU.md](docs/CAMPAIGN-MENU.md) | Campaign ▾ header menu (built in 1.8.17) |
| [docs/QUICK-LINKS.md](docs/QUICK-LINKS.md) | Quick links bar under the header (Party / Conditions / Calendar) |
| [docs/CALENDAR.md](docs/CALENDAR.md) | In-world clock on the Quick bar (`Calendar/Calendar.md`) |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Pull request expectations |
| [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) | Community standards |
| [SECURITY.md](SECURITY.md) | Vulnerability reports |
| [ATTRIBUTION.md](ATTRIBUTION.md) | SRD / Open5e licensing |

## Contributing

Want to help? Use **Node.js 22+**, then `npm ci`, `npm run typecheck`, `npm run lint`, and `npm test`. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Small doc fixes and the ideas under [docs/ROADMAP.md](docs/ROADMAP.md#good-first-contributions) are the best first PRs.

Keep the product **table-first**: laptop DM console + player TV in the same room. Online multiplayer, accounts, and “make it a full VTT” work are out of scope — see the [roadmap](docs/ROADMAP.md#out-of-scope).

## Campaign folders

Campaigns are ordinary folders on disk. **Campaign → New campaign…** picks a system and a look, then scaffolds the standard layout; **Campaign → Open campaign…** reads any folder and fills in missing pieces. Folders without `"system"` in `campaign.json` default to D&D 5e. Theme is saved on the campaign and can be changed from Help & settings or Start Here.

```
Start Here/       hub notes (Overview.md — opens first)
Sessions/         run guides, game night sheets, and session recaps (+ Art/)
Party/            PC sheets (+ Art/)
NPCs/             named people (+ Art/)
Bestiary/         creatures (+ Art/)
Places/           towns, sites, shops (+ Art/)
Factions/         guilds and houses (+ Art/)
Spells/           campaign spell copies
Gear/             weapons, equipment, magic items
Maps/             Art/ + Print/ (map notes with DM pins)
Handouts/         letters and props (+ Art/)
Audio/            Music / Ambience / Sfx (your files)
Reference/        trackers and cheat sheets
Archive/          recaps and old drafts
```

How to use it: **[docs/GUIDE.md](docs/GUIDE.md)**. Full authoring: **[docs/CAMPAIGN.md](docs/CAMPAIGN.md)**. Console reference: **[docs/TABLE.md](docs/TABLE.md)**. Step recipes: **[docs/RECIPES.md](docs/RECIPES.md)** (also in the app **Help** panel). Markdown/`statblock` reference: **[docs/MARKDOWN.md](docs/MARKDOWN.md)**.

Book text for Lookup is **not** part of a campaign and is **not** shipped. On a **D&D 5e** campaign, put Player’s Handbook and Dungeon Master’s Guide exports in the app `Additional Books/` folder (or `%APPDATA%\Tableside\Additional Books`). When those files are present, Lookup grows extra filters and searches that text. The SRD stays available either way. Filenames must contain `Spell`, `Equipment`, or `Magic Item` — details in [Additional Books/README.md](Additional%20Books/README.md). Pathfinder 2e and Vampire 5th campaigns do not load book dumps.

## Attribution

This work includes material from the System Reference Document 5.2 (“SRD 5.2”) by Wizards of the Coast LLC, available at https://www.dndbeyond.com/srd. The SRD 5.2 is licensed under the Creative Commons Attribution 4.0 International License, available at https://creativecommons.org/licenses/by/4.0/legalcode.

Structured data is republished via the Open5e API. See [ATTRIBUTION.md](ATTRIBUTION.md).

The Pathfinder 2e and Vampire 5th packs are original Tableside table material. They are not official Paizo or Paradox products and do not ship published adventure or clan/discipline book text.

Tableside is an independent project and is not affiliated with Wizards of the Coast, Paizo Inc., or Paradox Interactive.
