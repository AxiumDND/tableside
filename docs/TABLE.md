# At the table

How the DM console and player window work during a session. **New to Tableside?** Start with [GUIDE.md](GUIDE.md) (first night, music, crawl, maps). This page is the control-by-control reference.

## Layout

| Area | Role |
| --- | --- |
| Title bar | Window title bar: Tableside with the version underneath, campaign name, **Campaign** menu (recents + Open / New), **Table** / **VTT**, and **Settings** / **Views** at the top-right. |
| Session strip | Back / Next, **Show to players**, **Clear**, **Party**, **NPCs**, **Conditions**, **Skills**, **Lookup**, **Prep**, and **Table**. |
| Pane header | Collapse icons sit above the library, content, and inspector. They stay visible when a pane is collapsed so you can expand it again. |
| Library | **Players see** 16:9 preview, caption, Hide / Show, Clear, and Show player TV controls, then Search, Add, the campaign file tree, and the dice tray at the bottom. The preview stays visible while the library is open unless you hide it. |
| Center | Open note, image, PDF, map, or audio preview. |
| Inspector | Combat, Music, Lookup, NPC, Improvise, Links, and Settings as tabs. |
| Views | Command palette, Prep / Session / Map, Web sheet, Dice, Combat, Music, Preview, Calendar, and Go. Dice opens the tray drawer when the library is collapsed. Preview shows **Players see**. Calendar opens −Day / hour / +Day / Morning; **Show sun on TV** is a sun / moon mark, not the open file. |

**Table mode** is the default. It is the in-person night below: this console plus the local player TV. **VTT mode** is the remote-table path. **Share table** starts a local HTTPS player site on this PC and shows one table link. A new player opens that link in a laptop browser, chooses a username and password, and sets a character name they can change later. Returning players sign in with the same username and password. Accounts and password hashes stay in Tableside user data on this PC, not in the campaign folder. The DM can kick or remove a seat, reset a password, and rotate the table link. After **Show to players** on a battle map, signed-in players see that map, fog, and tokens. They may pan and zoom the map. When the DM shows art, the player view stays fixed on that picture. The DM assigns each seat a PC token; a player can move only that token. The host snaps the drop to the 5 ft grid, writes the map note, and updates the other seats and the local TV. Players cannot paint fog or move someone else’s token. Switching back to **Table mode** ends the share and stops the player site. House port forward, a public hostname, and the 5G login-page check are setup only and are not verified. The last chosen mode is remembered; the public host does not start until **Share table**.

Two Electron windows open: the DM console, and a fullscreen **player** window on a second monitor. **Close** on the Players see preview shuts the player window so you can use the TV for something else. Pick a monitor or **Show to players** to open it again. **Theme** is a campaign setting (Classic fantasy, Light, Sci-fi, Vampire, Cyberpunk, Digital rain): New campaign asks for it, Open applies `campaign.json`, and you can change it from **Help & settings** or **Start Here**. Sci-fi can turn on **Hologram portraits** for party, NPC, beast, and gear art. Digital rain can turn on **Falling code** in the file list and notes. The player TV stays black.

## Start a session

1. **Sample** — copies Greystead (the 5e level-1 one-shot) into user data and opens it (safe to edit). On install or update, the copy is replaced when the bundled `sampleRevision` is newer. First launch with no campaign folder does the same.
2. **Campaign** (title bar) — one menu. Other recent folders (name + path) are listed first; the open folder is omitted. Missing folders drop off the list when you try them. **Open campaign…** picks any folder on disk. Folders without `"system"` in `campaign.json` run as D&D 5e. **New campaign…** picks a system (D&D 5e, Pathfinder 2e, or Vampire 5th), then a look, then an empty folder; Tableside scaffolds the standard layout. Changing system later is not supported. Theme can change any time from Start Here. The empty start screen uses the same **Campaign** menu next to **Sample**.

With more than one display, use **Players see** in the library to put the player window on the TV/monitor facing the table. Close that window when you do not need it. The player window is built on that screen’s pixels (a 1080p TV next to a 4K laptop stays sharp after a restart or after you unplug the TV).

## Show maps and art

1. Open a note that embeds `![[image.png]]`, or open an image from the tree.
2. Click the image so it is selected.
3. Press **Show to players** — the player screen fades in over ~5 seconds on black. Stills scale up or down to fit by width or height with a black inset (Help & settings → **Picture padding**, default 4%). Maps stay edge-to-edge. On Gear, Spells, Places, and Factions sheets: **Show art to players** (`Alt+S`) is picture only; **Show item to players** (`Alt+I`) adds the title, facts, and player-facing notes (`[!gmonly]` stays hidden unless you **Shift+click** / **Alt+Shift+I**).
4. **Clear** (header or preview) blanks the player screen.

**Players see** in the library mirrors the player window: the 16:9 preview, caption, **Hide** / **Show**, **Show player TV**, Windowed / Fullscreen, and Display. **Views → Preview** shows it again after Hide.

PDFs open in the center pane for you; they are not sent to the player display as images. Export or screenshot maps you want to show, or use image files under `Maps/Art/`.

## Opening crawl (Sci-fi)

In a Sci-fi campaign, a `> [!crawl]` (or `> [!opening]`) block in any note shows an **Opening crawl** card. **Play** opens a starfield on the player screen and the Players see preview: two seconds of stars, an original far-off line (about eight seconds), a generic title emblem (or the first `![[image]]` in the block), then a perspective title crawl. Optional `music: Audio/Music/…` (or **Crawl music** on the card) fades mood out on Play; the crawl track starts half a second before the emblem (silence through the far-off line) and runs for **1:32** — longer files fade out there — then resumes the previous mood when that window ends, you **Stop**, or you **Clear**. Optional `end: ![[…]]` (or **End image** on the card) fades in a closing still when the crawl finishes. After the crawl ends (or you Stop), Combat **Show to players** can overlay initiative on that still. **Show to players** on another picture fades from that still (~5s) instead of cutting. Edit title, far-off line, emblem, crawl music, and crawl text on the card — they write back into the note. `preface: none` skips the far-off line. The callout title is the heading; the body is the scrolling text. **Clear** or `Alt+X` stops the picture and restores mood music. Other campaign looks still show the card so the note stays readable; Play stays disabled until the look is Sci-fi. Write your own words — Tableside does not include licensed crawl text or music files.

## Campfire chronicle (Classic / Light / Vampire)

A `> [!legend]` (or `tale` / `chronicle`) block plays a parchment rise on the player TV. Optional `end: ![[…]]` fades in a closing still when the tale finishes. After the tale ends (or you Stop), Combat **Show to players** can overlay initiative on that still. **Show to players** on another picture fades from that still (~5s) instead of cutting.

## Music & sound

**Music** (header) opens a mixer that is separate from the player picture. **Clear** blanks the TV image; it does not stop audio. Use **Stop all** on the mixer.

| Strip | Source | Playback |
| --- | --- | --- |
| Music | `Audio/Music/<mood>/` (Combat, Creepy, General, or any extra folder) | Pick a mood, then Play / Pause / Skip / Stop. In order or Shuffle stays in that mood. **Loop** (on by default) repeats the playlist: the next track plays when one ends, then wraps to the first. A mood with one file loops that file. Crossfades when the track or mood changes. |
| Ambience | `Audio/Ambience/` (folders or loose files) | Pick a bed, then Start / Stop. One looping bed |
| Soundboard | `Audio/Sfx/` (subfolders are headings) | Click a one-shot; several can overlap |
| Master | — | Whole mix + mute |

Each strip has its own volume. **Now playing** shows the current music track and ambience bed, with elapsed time and length. Music and ambience fade in and out over five seconds; **Stop all** fades both. **Output** picks the Windows audio device (laptop, HDMI TV, headset). The mix uses that device whether the player view is open or closed. Drop your own `.mp3` / `.ogg` / `.wav` / `.m4a` files into `Audio/Music`, `Audio/Ambience`, or `Audio/Sfx` — files in `Audio/` itself are ignored. Tableside does not include music. Volumes, last playlists, and the output device save in hidden `audio.json`. With **Combat music** ticked on the Combat panel, **Start combat** plays `Audio/Music/Combat` and **End combat** returns to `Audio/Music/General`.

Each strip has **Add audio…**. Right-click an Audio folder works the same. Opening a track in the tree is a DM preview only.

## File tree

- Click a note, image, or PDF to open it. Folders start collapsed; the folder that holds the open file (and its parents) expand so you can see it. Click a folder again to collapse it and browse elsewhere — opening a different file expands its folder. `Art/` stays collapsed — portraits load from there onto the `.md` sheets.
- **Search** (hidden until you click it next to Files, or press `Ctrl+F` / `/`) finds notes, maps, and art by name. Results are a flat ranked list with folder paths — `Esc` clears, then hides the box.
- **Right-click** a folder (or empty tree area) to create a player, party roster, NPC, monster, spell, gear, game night sheet, session recap, map, place, shop, or faction. **Add art…** on Party, NPCs, Bestiary, Places, Factions, Spells, Sessions, Maps, Handouts, a Gear subsection, or the `Art/` folder itself copies pictures into that folder’s `Art/` (creates it if needed). Name art like the sheet (`Ghoul.webp`) so portraits attach. **Add files…** still imports notes and PDFs into the folder you clicked. Gear has **Weapons**, **Armor**, **Equipment**, and **Magic Items** — right-click the subsection to add a note or art there.
- Right-click a file to **Duplicate…**, **Add art here…** (into that folder’s `Art/`), add files beside it, or **Delete…** (asks first).
- Creating **New player / NPC / monster / spell / gear / game night sheet / session recap / party roster / map / place / shop / faction** fills the built-in sheet for that type and the name you type. **Add web sheet** on a Party, NPC, or monster sheet stores a character or monster page URL; **Show web sheet** / **Show note** flip between the live page and the campaign note — sign in on that page if asked. Copy AC and HP onto the Party sheet if you want them in Combat. **New game night sheet…** is Party + Scenes (copy a `[!scene]` block to add beats) and links every existing `Party/` sheet. **New session recap…** is after-the-table notes on what happened (plus `[!gmonly]`). **New party roster…** on `Party/` is who is travelling together (companions stay in `NPCs/` and are linked in the same `[!party]` list; read mode shows race / class / AC / HP / PP from those sheets). **New place…** / **New shop…** live on `Places/` and include bundled default art (town, dungeon, mountain, swamp, inn, and similar). **New faction…** is on `Factions/` (thieves’ guild, city watch, cult, and similar).
- **New map…** lets you choose an existing campaign image or **Load image…**. Loaded files are copied into that folder’s `Art/` (usually `Maps/Art/`) and named to match the map.
- `campaign.json`, `combat.json`, `audio.json`, `README.md`, and `Templates/` stay hidden from the tree.

Navigation: **← Back** in the note header, **Alt+←**, or mouse back button.

## Notes center

- **Edit** / **Save** — markdown editor (`Ctrl+S` saves, `Esc` cancels, Tab inserts two spaces).
- **Links** — heading jump list for long session notes.
- Wikilinks open other notes; images stay clickable for **Show to players**. A `> [!crawl]` block is an Opening crawl card — **Play** in Sci-fi sends it to the player screen.
- Sheets with a `statblock` (Party / NPCs / Bestiary) open in sheet view with **Add to combat**.
- Map notes (` ```map ` fence) show **Pan / Pin / Token / Fog** — extra controls open as a submenu under the selected tool. Pins stay DM-only. On **Pan**, **Scale map** click two points that are 5 ft (or another length) apart; tokens snap to that grid. **Line / Cone / Round / Square** plus **ft** overlay a spell template (DM-only). Large/Huge stay 2×/3× a Medium token. Select a token → **Add to combat** (Shift+click to gather more, then **Add selected**; **Add all to combat** takes every token on the map). **Cnd** for conditions; chips stay in sync with the tracker. **Show to players** follows crop, fog, tokens, and those condition chips.
- Night-sheet combat and treasure cards support per-block **Edit** (structured forms + lookup). Combat sections also show **Add to initiative** when combatants resolve — see [CAMPAIGN.md](CAMPAIGN.md).
- **Help & settings → Currencies** edits coin denominations for treasure blocks.
## Combat panel

Open with **Combat** in the header.

| Control | What it does |
| --- | --- |
| **Add all players** | Loads every `Party/` sheet (skips names already in the list) |
| Bestiary filter + click | Adds that creature from `Bestiary/` |
| Manual row | Name / Init / HP, plus AC (5e/PF2e) or Willpower and Hunger (Vampire 5th) |
| Init box | The number only. Click it to type a PC’s table roll, step with + / −, set the bonus, or roll 1d20 |
| **Start combat** / next-round controls | Begins round 1. **Previous turn** / **Next turn** step back or forward on the list (Previous undoes a too-fast Next, including wrapping the round). With **Combat music** ticked, Start combat plays the `Audio/Music/Combat` playlist |
| Current name | After Start combat, the header shows the current combatant’s full name. Hover a truncated row name for the full name. Rows do not label PC / NPC / monster. |
| Eye / view | Opens that combatant’s rollable statblock without changing the turn |
| **Cnd** | Toggle conditions (Poisoned, Prone, …) on that PC, NPC, or monster. Same picker on a map token that is in this fight |
| **Show to players** | Superimposes initiative order on the current player image |
| **Combat music** | Tick to switch music on Start / End combat. Untick to leave the mixer alone |
| **×** on a row | Removes that combatant (asks first). If it was their turn, the next name in initiative takes the turn |
| **End combat** | Empties the tracker (confirm dialog). With **Combat music** ticked, returns to the `Audio/Music/General` playlist |

State saves to `combat.json` in the campaign folder.

### What players see on the overlay

- Names in initiative order, current turn highlighted
- D&D 5e: **Bloodied** on enemies/NPCs under half HP; **Unconscious** on PCs at 0 HP; **dead** on monsters/NPCs at 0 HP
- Pathfinder 2e: **Wounded** under half HP; **Dying** on PCs at 0 HP
- Vampire 5th: **Health**, **Willpower**, and **Hunger** (0–5)
- Conditions you set on a row (Poisoned, Prone, …) also appear
- No extra secrets (full HP pools stay on the DM tracker)

## Tools (session strip)

**Lookup**, **Prep**, and **Table** on the session strip open the inspector. Pick **Lookup**, or **NPC** / **Links** under Prep, or **Dice** (Box of Doom) / **Timer** / **Improvise** under Table. The inspector keeps Combat, Music, Lookup, and the other tools as tabs, so opening Lookup does not hide whose turn it is. Library, content, and inspector each collapse. `Ctrl+K` opens the command palette.

### Lookup

Offline MiniSearch over the **open campaign’s system pack**. D&D 5e uses the bundled SRD 5.2.1 snapshot (conditions, spells, monsters, weapons, rules, Axium goods). Pathfinder 2e uses a small original core. Vampire 5th uses original table procedures only.

- Filter chips narrow the category.
- Monster results can **Add to combat**. On 5e, Lookup shows the bundled D&D-fantasy default portrait when one exists. Spells show the emblem for their school of magic. Weapons and gear show still-life item art the same way.
- With a campaign open, **Add to Bestiary / Spells / Gear** writes a campaign markdown note (skipped if a same-named note already exists). Adding a 5e monster also copies its default portrait into `Bestiary/Art/` if the campaign does not already have one.
- Optional book files add chips like PHB 2024 / PHB Gear / DMG Items / Ravenloft / MM2024 on **5e campaigns only** — [Additional Books/README.md](../Additional%20Books/README.md). Use the **Additional books** link in Lookup to jump to the writable location.

Step-by-step save flow: [RECIPES.md](RECIPES.md#lookup--campaign-note).

### NPC

Pick a race (5e) or ancestry (Pathfinder 2e), then **Name flavor** for how the names should sound — Classic fantasy (default race lists), Norse, Greek mythology, Celtic / Gaelic, Roman / Latinate, Arabic / desert-fantasy, Slavic, or East Asian–inspired. Vampire nights use **Name tradition** instead (no separate flavor picker). Optional feminine / masculine style. **Copy** puts one on the clipboard. **New NPC…** writes a sheet under `NPCs/` and fills **Species** from the race/ancestry pick. Optional portrait picks can be hidden from this tab.

### Improvise

2024 **healing potions** (common through supreme: dice and average) and **improvised damage** (d10 steps and setback / dangerous / deadly by level). Falling: 1d6 per 10 feet, max 20d6.

### Dice

Set a DC, a d20 modifier, and **Normal**, **Advantage**, or **Disadvantage**. **Show** fades the check over whatever is already on the player TV and waits (two dice for advantage or disadvantage). **Roll** tumbles, then holds **Success** or **Failure**. **Fade out** returns to that picture. Natural 20 always succeeds; natural 1 always fails. The roll clatter plays on the Music **Sfx** layer as the dice land; uncheck **Play sound on Roll** to silence it.

### Timer

Set minutes (1 / 3 / 5 / 10, or a custom 1–120). **Show** fades a full hourglass over whatever is already on the player TV and waits. Changing minutes on a waiting glass updates that timer. **Start** begins the countdown. **Pause** / **Resume** hold the sand; **Reset** fills the glass again for the selected minutes. **Fade out** returns to that picture. The glass stays empty at zero until you fade out. Optional chime plays on the Music soundboard **Sfx** layer (same fader as dice; the **Hourglass** chip is on that board); uncheck **Chime at zero** to silence it. Last Show wins against Box of Doom. Header **Clear** takes the timer with the rest of the TV. Not saved to the campaign.

### Links

Curated D&D prep sites open in your browser (not embedded). Categories: rules & characters, maps & battlemaps, tokens/portraits, GM advice, generators, music & ambience, and puzzles/traps/tables.

## Help & settings

**Help & settings** in the header opens a side panel: campaign look, then quick start, player screen, files and maps, combat and game night sheets, Lookup, dice, and shortcuts. Click a heading to open it; click again to close.

## Dice tray

Bottom of the left library: quick d4–d100 buttons plus a custom expression field (for example `2d6+3`). When the library is collapsed, **Dice** on the collapsed library rail, **Views → Dice**, or the command palette opens the same tray as a drawer. **Adv** and **Dis** apply to d20 rolls from the tray and statblocks. Uncheck **Show rolls to players** to keep tray and statblock rolls off the player TV; uncheck **Play roll sound** to mute the clatter. Pick the player TV **dice bag** look (Ivory resin, Obsidian, Ruby translucent, and more) under Help & settings → Settings → Dice. One die, two dice, and a handful each have their own recording (same clips on Music → Soundboard as **Dice (one)** / **Dice (two)** / **Dice (handful)**). Box of Doom uses the matching clip. The tray keeps the latest roll plus four lines; **View log** opens every roll this session with the full face breakdown. **Clear log** empties both. Tray rolls and sheet chips (Init, scores, saves, to-hit, damage) throw 3D dice across the player TV. Most dice land the result face flat to the screen. A d4 sits on a face as a pyramid (two sides toward the table), with the result at the top point. A d100 throws a tens die (00–90) and a ones die (0–9). The existing right-hand card still shows the expression, modifier, and total after they land. The compact Players-see preview and Box of Doom stay on the card. In 5e campaigns, damage chips on statblocks also offer **Crit** (double the dice).

## Keyboard and mouse

| Input | Action |
| --- | --- |
| Alt+← | Back in note history |
| Mouse back (button 4) | Back in note history |
| Alt+S | Show selected art to players |
| Alt+I | Show item/place/spell details to players (Shift includes GM-only) |
| Alt+X | Clear player screen |
| Alt+T | Next combat turn (opens Combat) |
| Alt+Shift+T | Previous combat turn (opens Combat) |
| Ctrl+S (while editing) | Save note |
| Esc (while editing) | Cancel edit (prompts if dirty) |
| Esc (dialogs) | Dismiss confirm dialogs |

## After the session

- Combat state remains in `combat.json` until you clear it.
- Note edits write straight to the campaign folder (Obsidian vaults stay in sync on disk).
- **Sample** lives in `%APPDATA%\Tableside\samples\greystead`. Tableside refreshes it automatically when the bundled `sampleRevision` in `campaign.json` is newer than your copy. Delete that folder and click **Sample** to force a refresh. Keep lasting edits in your own campaign folder.
- **Updates** — if you are online, a newer GitHub **Latest** release can show a dismissible bar. Help → Updates to check by hand. **Include test (beta) updates** also offers Pre-releases. Offline, nothing is shown.
