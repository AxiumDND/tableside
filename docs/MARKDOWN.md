# Markdown and statblocks

Reference for note syntax Tableside understands. How to use the app: [GUIDE.md](GUIDE.md). Folder layout: [CAMPAIGN.md](CAMPAIGN.md). Console: [TABLE.md](TABLE.md).

## Supported files

| Extension | Behavior |
| --- | --- |
| `.md`, `.markdown`, `.txt` | Notes (rendered markdown) |
| `.png` `.jpg` `.jpeg` `.webp` `.gif` `.svg` `.bmp` | Images (preview + Show to players) |
| `.pdf` | DM-only preview in an iframe |
| `.mp3` `.ogg` `.wav` `.m4a` `.flac` `.webm` `.aac` | Campaign audio (`Audio/`). Preview in the note pane; play at the table from **Music** |

## Wikilinks

```markdown
[[Brother Pell]]
[[Brother Pell|the priest]]
[[Session 3#The Offer]]
```

- Resolved by note **stem** (filename without extension), case-insensitive.
- `PC — Name` sheets match searches for `Name`.
- Prefer unique stems; if several match, Party / NPCs / Bestiary sheets win, then notes near the current file.
- Image embeds use `![[…]]` and are not treated as note links.
- Saving a note renames the file to match its `#` title when that title changed (Party `PC —` and Session `— Game Night Sheet` stems are kept). Wikilinks are not rewritten automatically.

## Image embeds

```markdown
![[Greystead.webp]]
![[The Grey Mare.webp]]
```

Resolution order (simplified): same folder, that folder’s `Art/`, campaign-wide match by filename. Put portraits next to the sheet in `Art/` and name them like the character when you can.

Click an embedded image in the DM view to select it, then **Show to players**.

## Callouts

Obsidian callout form:

```markdown
> [!TYPE] Optional title
> Body line
> More body
```

| TYPE | Aliases | Rendering |
| --- | --- | --- |
| `readaloud` | `flavor` | Read-aloud card |
| `scene` | `beat` | Scene card on a game night sheet. Optional `![[art]]` (right-side frame), description, nested `readaloud` / `gmonly` / `combat` / `treasure`, optional secrets/NPCs, and **At the table** cues (place, map, checks, music, sound, leads to). Copy a whole scene block to add another beat. |
| `combat` | `encounter`, `fight` | Combat card with **Add to initiative**. Nest inside a `scene` or place at document level. Structured **Edit**: Party on/off (default on), foe list with counts, **Add combatant…** (NPCs / Bestiary / SRD / books — missing monsters copy into `Bestiary/`). Body stores `**Combatants:**` plus optional notes. |
| `treasure` | `loot`, `hoard` | Loot card for coin, mundane gear, and magic items. Nest inside a `scene` or at document level. Structured **Edit**: coin boxes, **Add item…** (Gear / SRD / books — missing items copy into the matching `Gear/` subfolder), mundane/magic lists. Coin abbreviations come from **Help & settings → Currencies** (default `pp · gp · sp · cp`). Prefer `[[Gear wikilinks]]`. |
| `crawl` | `opening` | Opening crawl card. Edit title, far-off line, emblem, crawl music, and crawl on the card (writes back to the note). **Play** (Sci-fi look only) shows a starfield, an original far-off line (`preface:`; `none` skips it), a generic title emblem (or the first `![[image]]`), then a perspective prologue. Optional `music: Audio/Music/…` fades mood out on Play; the crawl track starts half a second before the emblem and runs for 1:32 (longer files fade out there), then resumes mood when that window ends, you Stop, or you Clear. Optional `end: ![[…]]` fades in a closing still when the crawl finishes. **Show to players** on another picture fades from that still. Write your own words — Tableside does not include licensed crawl text, logos, or music files. |
| `phone` | `call`, `incoming` | Phone-call card. Body is an NPC wikilink (`[[Name]]`); **Edit** → **Choose NPC…** writes that link. **Play** uses the NPC sheet’s display name and portrait on an iPhone-style overlay. **Answer** stops the ring; **Hang up** fades out. Optional `ring: ![[tone.mp3]]`. Works on every campaign look. |
| `hyperspace` | `jump`, `lightspeed` | Jump card. Optional `ship: ![[…]]` (fullscreen still after enter) and `planet: ![[…]]` (table still after exit). Optional `enter:` / `loop:` / `exit:` audio under `Audio/Sfx` (enter and exit play once; loop holds while the ship still is up). Until ship/planet are set, a generic bundled pair is used. **Enter hyperspace** holds a starfield, fades in original streaks, then holds the ship with no overlay. **Exit hyperspace** fades the streaks in, then the planet. **Abort** cancels. |
| `gmonly` | `secret` | Collapsible GM-only. On Gear / Spells / Places / Factions, **Show item to players** omits these unless you Shift+click (or Alt+Shift+I). |
| `infobox` | — | Sheet header (often with portrait + facts table); not split like other callouts |
| `tip` `warning` `note` `info` `danger` `success` `example` `abstract` | — | Styled callout cards |
| `calendar` | `almanac`, `datebook` | In-world clock. Lives in `Calendar/Calendar.md`. **Views → Calendar** reads this fence for date, time, and Day / Night. Optional player-TV sun / moon mark. See [CALENDAR.md](CALENDAR.md). |
| other | — | Generic callout |

Trailing `+` / `-` on the type (Obsidian fold) is accepted; fold state is not persisted.

## Combat sections

Prefer a fenced combat block (nestable in a scene):

```markdown
[!combat] Combat 1 — the door
**Combatants:** [[Vesper]] · [[Cultist]] ×3 · party

- Telegraph:
- Cut if running long:
[!/combat]
```

Aliases: `encounter`, `fight`. Skip titles that say `no combat`.

Default new blocks start as `**Combatants:** party` only — add foes in **Edit** or by writing wikilinks. Do not leave `[[Monster Name]]` stubs.

Legacy: a `#` or `##` heading still counts as combat if it matches `/combat|encounter|⚔/i` and does **not** match `/no combat/i`.

Preferred combatant line:

```markdown
**Combatants:** [[Vesper]] · [[Cultist]] ×3 · party
```

Also accepted: `Combatants:` without bold; separators `·` `|` `,` `;`; counts `×2` / `x2`.

Fallback: wikilinks in the section to Party / NPCs / Bestiary notes, and bold labels in simple tables (`| **Name** | … |`) when they look like creature names.

`party` means every note under `Party/` (roster-named notes skipped).

## Treasure blocks

```markdown
[!treasure] Cache — hearth stones
**Coin:** 2 pp · 40 gp · … sp · 5 cp
**Mundane:**
- [[Rope]]
**Magic:**
- [[Cloak of Elvenkind]] (attunement)
**Hidden:**
**Notes:**
Under the hearth.
[!/treasure]
```

Aliases: `loot`, `hoard`. Coin abbreviations follow campaign currencies. Leave **Hidden** empty when unused. Prefer Gear wikilinks so read mode can open the sheet and show a hover preview.
## Map notes

A note with a fenced `map` block opens as a map view (image fills the center). Scroll to zoom, drag to pan (or use **Pan**).

**Battle** (default): pins are **DM-only** room keys. Tokens (party, NPC, and monster portraits) **show on the player screen**. **Show to players** sends the image, the current crop, fog of war, and tokens.

**Region** / **World** (`kind: region` or `kind: world`): hide tokens, fog, and scale tools. Pins are place markers — optional `note:` links a Places sheet — and show on the player TV by default (**Pins on TV** / **Pins DM-only** toggles that). Use these for travel maps, not dungeon fights.

Put the picture in `Maps/Art/`. Right-click **Maps/** → **New map…** to pick Battle, Region, or World, then an existing campaign image or **Load image…**.

~~~~markdown
```map
image: Crypt Level 1.jpg
pins:
  - id: a
    x: 0.22
    y: 0.31
    label: A1
    heading: Room A — Entry
tokens:
  - id: jasper
    kind: pc
    source: Party/PC — Jasper Alderwick.md
    x: 0.48
    y: 0.62
    label: Jasper
  - id: dire-wolf
    kind: monster
    source: Bestiary/Dire Wolf.md
    x: 0.62
    y: 0.40
    space: large
    label: Dire Wolf
tokenScale: 0.05
```
~~~~

- `image` — filename, resolved like `![[…]]` (same folder, then `Art/`).
- `kind` — `battle` (omit), `region`, or `world`.
- `showPins` — optional override for whether labeled pins go to the player TV (default off for battle, on for region/world).
- `x` / `y` — 0 to 1 across the image (not pixels).
- `heading` — battle maps: matches a `##` in **this** file. Clicking the pin shows that section.
- `note` — region/world maps: Place (or other) note stem to link; the pin form offers Places/ names.
- Click **Pin**. Pins start **locked** — **Unlock pins** before **Add pin**, **Edit pin**, or **Delete pin**. The exception is an empty map: you can place the first pin while locked. **Edit pin** changes label/heading (**Save**); unlock to drag. **Delete pin** removes a pin you click.
- Click **Token** for the token submenu: pick a Party / NPC / Bestiary sheet, then click the map. The sheet’s portrait is cropped to a circle (initials if there is no image); the name sits under the token. Party sheets named `PC — …` still pick up `Art/Character Name.png`. Drag to move — tokens snap to the 5 ft grid. Large is 2× Medium, Huge 3×, Gargantuan 4×, Tiny ½×, from the creature’s `size` on its sheet. Drop the same monster more than once for multiples. Select a token and **Add to combat** to put that creature on the tracker (a second Add opens Combat instead of duplicating). Shift+click to select more, then **Add selected**; **Add all to combat** adds every token on the map. **Cnd** on a token in the fight toggles the same conditions as the Combat panel; chips appear on the DM map and the player TV. **Delete token** removes the selected one. Tokens are stored in the same `map` fence (`kind` is `pc`, `npc`, or `monster`; `space` is the size category; optional `combatantId` binds this fight’s tracker row; `tokenScale` is one 5 ft square as a fraction of map width, also the Medium diameter).
- On **Pan**, **Scale map** then click two points that are 5 feet apart (or type another length in the **ft** box). That sets `tokenScale`. Shift+scroll while Scale map is armed nudges the square size. Old maps keep working from the stored `tokenScale`.
- On **Pan**, **Line** / **Cone** / **Round** / **Square** plus the second **ft** box drop a spell-area template on that grid (default 30 ft). Line is 5 ft wide; cone is a 90° sector (as wide as it is long). Click origin and drag to aim; **Round** is a radius at the click; **Square** is a cube (side length) centered on the click. Templates are DM-only and not saved. Esc or the same button clears. Shift+scroll while a template is armed nudges feet by 5.
- Click **Fog** for hide / reveal, brush size, **Cover all**, and **Clear fog**. Players see solid black over tokens in hidden areas; you see a translucent overlay with tokens still grabable on top. Fog is stored in the same `map` fence (`fog` / `fogSize`).
- **Pan** is the default: drag to move, scroll or the **Zoom** slider to zoom, **Fit** resets. **Scale map** sets the 5 ft grid. **Line** / **Cone** / **Round** / **Square** overlay a feet-sized template. **Show to players** follows crop, fog, and tokens — pins stay DM-only.

Room writeups stay in the same markdown file:

```markdown
## Room A — Entry

Read-aloud, checks, loot.
```

## Statblock fence

Primary form — YAML-like fields inside a fenced block:

~~~~markdown
```statblock
layout: Basic 5e Layout
name: Dire Wolf
size: Large
type: beast
alignment: unaligned
ac: 14
hp: 37
hit_dice: 5d10+10
speed: 50 ft.
stats: [17, 15, 15, 3, 12, 7]
saves:
  - str: 5
  - dex: 4
skills:
  - perception: 3
damage_immunities: "Poison"
damage_resistances: "Cold"
damage_vulnerabilities: "Fire"
condition_immunities: "Charmed"
senses: "Darkvision 60 ft., passive Perception 13"
languages: "—"
cr: 1
initiative: 2
traits:
  - name: Pack Tactics
    desc: "Advantage on attacks if an ally is within 5 ft. of the target."
actions:
  - name: Bite
    desc: "+5 to hit, reach 5 ft. Hit: 10 (2d6+3) piercing."
bonus_actions:
  - name: Example
    desc: "…"
reactions:
  - name: Example
    desc: "…"
legendary:
  - name: Example
    desc: "…"
```
~~~~

Notes:

- `stats` is STR, DEX, CON, INT, WIS, CHA in that order.
- `layout: Basic 5e Layout` is conventional for D&D 5e (Obsidian / Fantasy Statblocks style). Pathfinder 2e sheets use `Basic PF2e Layout`; Vampire 5th uses `Basic V5 Layout`. The parser mainly needs the keys above.
- An unfenced block that starts with one of those layout lines is also accepted.
- If there is no fence, sheets under Party / NPCs / Bestiary can still get a **fallback** block from the title and any AC/HP lines — always prefer a real `statblock` for combat.

### Fields used in combat UI

| Field | Use |
| --- | --- |
| `name` | Display name (file stem can override for PCs) |
| `hp` / `ac` | Tracker values |
| `stats` / `initiative` | Initiative bonus if no explicit bonus |
| `traits` `actions` `bonus_actions` `reactions` `legendary` | Rollable text on the combatant view |

Dice-looking phrases in action text (for example `2d6+3`, `DC 15`) are clickable in the rollable statblock view.

## Infobox sheets

NPC / PC sheet view looks for:

```markdown
> [!infobox]+
> ![[Name.png]]
>
> ### Tagline
>
> | | |
> |---|---|
> | **Role** | … |
> | **AC** | 15 |
> | **HP** | 44 |
> | **Web sheet** | https://www.dndbeyond.com/characters/12345678 |
```

A **Web sheet** row (also accepted as `Beyond` on older notes) stores a character or monster page URL. On a Party, NPC, or Bestiary sheet, **Add web sheet** writes the row (change it later with **Update link**); then **Show web sheet** (next to Edit) / **Show note** flip between the live page and the campaign note. Tableside does not import stats from that page.

Facts in that table surface in the sheet chrome. Keep the combat numbers in sync with the `statblock`.

## Templates

Right-click **New …** fills a built-in sheet from the campaign’s system pack. A leftover `Templates/` folder is hidden from the file tree but still used when those files are present:

| File (any of) | Creates |
| --- | --- |
| `Player.md` / `PC.md` / `Character.md` | Party sheet |
| `NPC.md` | NPC sheet |
| `Monster.md` / `Creature.md` | Bestiary sheet |
| `Spell.md` | Spells note |
| `Gear.md` / `Item.md` / `Equipment.md` | Gear note |
| `Game Night Sheet.md` / `Night Sheet.md` / `nightsheet.md` | Game night sheet |
| `Session Recap.md` / `Recap.md` / `Session Log.md` | Session recap |
| `Party Roster.md` / `Roster.md` | Party roster (who is travelling together) |
| `Map.md` | Map note (image + DM pins + tokens) |
| `Place.md` / `Location.md` / `Settlement.md` | Place note (town, site, wilderness, dungeon) |
| `Shop.md` / `Merchant.md` / `Inn.md` | Shop note (inn, stall, forge, temple) |
| `Faction.md` | Faction note (guild, church, house, cult) |

Leading HTML comments (`<!-- … -->`) are stripped when filling a new note from a template.

Placeholder text such as `Character Name` / `NPC Name` / `Monster Name` / `Place Name` / `Shop Name` / `Faction Name` / `Party Roster` is replaced with the name you enter. Game night sheets, session recaps, and party rosters also replace `{{party}}` with wikilinks to every `Party/` sheet (roster notes skipped).

## Editing tips

- Prefer Obsidian for long writing; Tableside is happiest as the table runner.
- Keep game night sheets short; put prose in the session note and link with `[[Session 3]]`.
- One creature or PC per sheet file so `[[Name]]` and portraits stay unambiguous.
