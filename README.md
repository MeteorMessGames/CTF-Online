# CTF-Online

An unofficial fan remake of **Capture the Flag** (1993), the DOS game by **Richard Carr** of **Carr Software**, in Rust, with online play-by-turn added. It aims to look, sound and behave like the original DOS game, plus extras.

> **You need your own copy of the original game.** No game data is included or ever will be: the program reads the graphics, sounds, maps and most of the text from *your* copy of the game at run time; some short messages and option texts worded as in the original are in this program's code. **[Buy the original from Carr Software](http://www.carrsoft.com/).** The shareware version 1.4 works too, with its own rules and its one built-in map. This project is not affiliated with or endorsed by Carr Software or anyone who owns the original.

## What it is

- **A faithful client.** Menus, dialogs, board, sidebar, sounds (including the original's Sound Blaster / OPL2 music and effects), the computer opponent, Learn mode tips and the turn playback follow the original and were checked against it running in DOSBox, pixel for pixel where possible.
- **Same files.** It loads and saves the original's `.SV2` saves and `.MD2` play-by-e-mail turn files.
- **Added features**
  - **Online games** against other players (F2): register, invite someone or post an open game, and take turns over the internet. The server replays every turn against the same rules engine, so moves are checked, not trusted.
  - **Windows and Linux** builds, window scaling, fullscreen, display filters (including a CRT filter that runs on the graphics card), mouse wheel in lists.
  - **Map Builder** (File menu): the original's map editor inside the game. It needs your `MAPBUILD.EXE`. Your own maps can be played online.
  - **Any folder:** Load, Save, Map Builder and the map list can open other folders and, on Windows, other drives.
  - **Updates** from inside the game: a patch-notes screen, signed downloads, and a version check before you start or join an online game.

## Screenshots

![The playing field: first turn, the global map at the top right, the team list below it](docs/screenshots/board.png)

![The game options dialog](docs/screenshots/game-options.png)

![The New Online Game screen, added by this remake: invite a player or post an open game, pick a map and preview it with View](docs/screenshots/online-new-game.png)

![The in-game update screen: patch notes, then OK installs, Cancel asks again next time, Skip ignores that version](docs/screenshots/update-available.png)

![The settings summary for both sides](docs/screenshots/settings.png)

![The vision mode picker](docs/screenshots/vision-mode.png)

## Running

1. **Make the game folder.** You need the commercial DOS version of Capture the Flag (the one with `CAPFLAG2.EXE`), or the shareware version 1.4 (see below). Put a folder named `game` right next to the program and copy files from the original into it (copying the whole original folder also works). I tested which files the program really needs by starting it from folders with files taken away:

   ```
   ctf-client(.exe)          <- this program
   game/
     CAPFLAG2.EXE            REQUIRED  menus, help and message text, sounds
     CAPFLAG.BIN             REQUIRED  graphics (sprites, title picture, fonts)
     BADLAND1.MAP            REQUIRED  the map it starts on when you give no map name
     CAPFLAG2.SCE            optional  the numbered scenarios; without it the Scenarios setting says "None"
     MAPBUILD.EXE            optional  needed for the Map Builder (version 3.0)
     the other .MAP files    optional  every .MAP file in the folder shows up in the map list
   ```

   The 40 maps of the original are `BADLAND1-3`, `BARREN1`, `BIGVIEW1-2`, `CABBAGE1`, `CHKRBRD1-3`, `CLUMBS1-3`, `DIAGON1`, `HEDGE1-4`, `HHW1-2`, `HOLLAND1`, `HW1-3`, `HWMT1-2`, `MAINE1`, `MERCED1-2`, `MW1`, `MWMC1-3`, `ORCHARD1-3`, `SOLIDWDS` and `WOODRDS1-3` (all `.MAP`).

   **Shareware 1.4:** the folder needs `CAPTURE.EXE` and `CAPTURE.BIN`. Versions 1.01 to 1.3 start as well, but without message texts and sounds.

   Nothing else from the original is used (not `FLAG.SCO`, the `.TXT`, `.BAT`, `.ICO` and `.DIZ` files). The game creates `FLAG.SCO` (high scores) and your saves (`.SV2`) and turn files (`.MD2`) in this folder. The folder can be anywhere if you pass its path as the first argument.
2. **Start it:** `ctf-client` (double-click on Windows), or `ctf-client path/to/game [MAPFILE-or-save] [seed]`. If `CAPFLAG2.EXE`, `CAPFLAG.BIN` or the start map is missing it shows a message saying so.

Handy keys while playing: `Esc` / `F12` Game Menu (picture size, filter, fullscreen, volume, sound, controls, scroll speed), `F10` File menu, `F2` online games, `F9` next filter, `F11` fullscreen. The in-game Help menu explains the rest. Set `CTF_NOSOUND=1` to run silently.

Two options in the Game Menu, both off at first: **Picture Size: Wide** fills wide screens without stretching and shows more of the map, and **Controls: Modern** lets you click to select people, move the view and walk, with the way and its cost shown first and an End Turn button under the team list. Neither shows anything the original would hide.

## Download

Ready-to-run programs for Windows and Linux (64-bit) are on the [Releases](https://github.com/MeteorMessGames/CTF-Online/releases) page. They contain no game files and know no server.

## Building

You need a recent stable Rust toolchain.

```
cd rust
cargo build --release -p ctf-client                                   # Linux
cargo build --release --target x86_64-pc-windows-gnu -p ctf-client    # Windows from Linux (mingw-w64)
```

Tests (some read your own game files; point `CTF_GAME_DIR` at them, they skip or fail without):

```
CTF_NOSOUND=1 CTF_GAME_DIR=/path/to/game cargo test --release
```

Build options (environment variables at compile time): `CTF_BUILD=<n>` turns on the update check for that build number.

## Layout

| Crate | What it holds |
|---|---|
| `rust/ctf-client` | the game: window, drawing, sound, menus, computer opponent, online screens, updater |
| `rust/ctf-rules` | the rules engine (movement, sight, capture, flags, scoring) |
| `rust/ctf-formats` | readers and writers for the original's save, map and data files |
| `rust/ctf-verify` | replays a submitted turn against the rules and compares the result (used by the online server) |
| `rust/ctf-crt` | the CRT display filter |
| `rust/ctf-cli` | `ctf`, a small command-line tool for accounts and turn files |
| `tools/` | `mkfont.py` (builds the menu font) and the OPL2 test generator |

## Online play

Play a game against another person over the internet, taking turns whenever it suits you, like the original's play-by-e-mail mode but without the e-mail. Press `F2` in the game to open the online screens:

- **Account:** register a name and log in. Your login is remembered on that machine.
- **Games:** see your games and whose turn it is, open one and play your turn.
- **New game:** invite a named player, or post an open game that anyone can join, with the usual game options.
- **Playing a turn:** you play your turn as normal, then End Turn sends it. When your opponent opens the game they watch a playback of what they could see you do, just like the original's PBEM playback.
- **Fair play:** every turn is checked by replaying it against the same rules engine the client uses, so a doctored turn is refused.
- **Games end properly:** a captured flag is announced to the other side, and a won game is marked finished for both players.

Online play needs a server to connect to, which is separate from this project.

## Updates

Published builds check the server for a newer build when they start and before you start or join an online game. A download is installed only if its size, checksum and an Ed25519 signature check out against the public key built into the program. The previous program is kept as `.old`.

## Status

Work in progress. Menus and dialogs match the original closely; the computer opponent matches the original's moves in most of the recorded games but not all; online play has been tested between two clients on a live server, not at scale. Expect rough edges and please open an issue.

## Legal

Unofficial fan project; "Capture the Flag" and the original game belong to their owners. This repository contains no files of the original game. The code is under the MIT licence (`LICENSE`), except the sound chip emulator `opl2.rs`, which comes from Nuked OPL3 and is under the LGPL 2.1 or later; the font is open-licensed (`NOTICES.md`). Don't send the original's files to anyone or put them in this repository.
