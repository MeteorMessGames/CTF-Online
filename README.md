# CTF-Online

An unofficial fan remake of **Capture the Flag** (1993, Carr Software) in Rust, with online play-by-turn added. It aims to look, sound and behave like the original DOS game, plus extras.

> **You need your own copy of the original game.** No game data is included or ever will be: the program reads the graphics, sounds, maps and text from *your* `CAPFLAG2.EXE`, `CAPFLAG.BIN` and `.MAP` files at run time. This project is not affiliated with or endorsed by Carr Software or anyone who owns the original.

## What it is

- **A faithful client.** Menus, dialogs, board, sidebar, sounds (including the original's Sound Blaster / OPL2 music and effects), the computer opponent, Learn mode tips and the turn playback follow the original and were checked against it running in DOSBox, pixel for pixel where possible.
- **Same files.** It loads and saves the original's `.SV2` saves and `.MD2` play-by-e-mail turn files.
- **Added features**
  - **Online games** against other players (F2): register, invite someone or post an open game, and take turns over the internet. The server replays every turn against the same rules engine, so moves are checked, not trusted.
  - **Windows and Linux** builds, window scaling, fullscreen, display filters (including a CRT filter), mouse wheel in lists.
  - **Updates** from inside the game: a patch-notes screen, signed downloads, and a version check before you start or join an online game.
  - The server address is kept in a sealed file, not plain text (see below).

## Running

1. Put your original game files into a folder named `game` next to the program (or pass the folder as the first argument).
2. Start it: `ctf-client` (double-click on Windows), or `ctf-client path/to/game [MAPFILE-or-save] [seed]`.

Handy keys while playing: `Esc` / `F10` File menu, `F2` online games, `F12` the client's own settings (filter, scaling, fullscreen, volume). The in-game Help menu explains the rest. Set `CTF_NOSOUND=1` to run silently.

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

Build options (environment variables at compile time): `CTF_BUILD=<n>` turns on the update check for that build number; `CTF_ADDR_KEY=<64 hex digits>` lets the build read and write a sealed server address.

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

Online play needs a server. **The server is not part of this repository**, and there is no public server: you run your own or use one you are given. The client talks to it over HTTPS with a small JSON API (`/api/register`, `/api/login`, `/api/games`, `/api/games/{id}/turn`, `/api/open`, `/api/update`, ...). The address is read from, in order: the `CTF_SERVER` environment variable, a remembered setting, a sealed `flag.dat` next to the program, or a plain `server.txt` next to the program.

`flag.dat` is made with a build that has an address key: `ctf-client --seal-address https://your.host/path > flag.dat`. This only keeps the address out of plain sight; the program must be able to open it, so it is not secrecy against someone who runs it and watches its traffic.

## Updates

Published builds check the server for a newer build when they start and before you start or join an online game. A download is installed only if its size, checksum and an Ed25519 signature check out against the public key built into the program. The previous program is kept as `.old`.

## Status

Work in progress. Menus and dialogs match the original closely; the computer opponent matches the original's moves in most of the recorded games but not all; online play has been tested between two clients on a live server, not at scale. Expect rough edges and please open an issue.

## Legal

Unofficial fan project; "Capture the Flag" and the original game belong to their owners. This repository contains only original code (MIT, see `LICENSE`) and an open-licensed font (`NOTICES.md`). Don't send the original's files to anyone or put them in this repository.
