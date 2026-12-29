# Building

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

A program you build yourself has no server address. To play online with it, set `CTF_SERVER=<address>` or put the address of a server into a file named `server.txt` beside the program.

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

## Updates

Builds with a build number check the server for a newer build when they start and before you start or join an online game. A download is installed only if its size, checksum and an Ed25519 signature check out against the public key built into the program. The previous program is kept as `.old`.
