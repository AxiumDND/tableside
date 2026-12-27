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

`TABLESIDE_USER_DATA` and `TABLESIDE_PLAYER_DATA` override those folders. `TABLESIDE_PORT` sets the house-host port (default 17443; internet nights use 443).

## Contracts kept

- Existing campaign folders open without conversion
- `vtt-table.json` seats keep the same username and password (`scrypt$` hashes)
- Table mode does not listen
- The player client talks to `/api/gate`, `/api/register`, `/api/login`, `/api/table`, assets, and token moves
- After this rewrite ships, a browser opening the table link only explains how to download the player client
