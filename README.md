# CTF-Online

**Capture the Flag**, the 1993 DOS game by Richard Carr, remade for Windows and Linux. Play it the classic way, or switch on modern controls and a wide picture. Play friends online, one turn at a time, or practice against five FlagBots.

**[Download](https://github.com/MeteorMessGames/CTF-Online/releases)** &nbsp;·&nbsp; **[Buy the original](http://www.carrsoft.com/)** &nbsp;·&nbsp; [Get started](#get-started)

> **You need your own copy of the original game.** The download has no game files in it: graphics, sounds and maps are read from your copy. This is an unofficial fan project, not affiliated with Carr Software.

<p align="center"><b>Modern</b><br><img src="docs/screenshots/modern-board.png" alt="The playing field in the wide picture, with the way and its cost shown before the click"></p>
<p align="center"><b>Classic</b><br><img src="docs/screenshots/classic-board.png" width="66%" alt="The same moment in the original 4:3 picture"></p>

<p align="center"><i>Same rules, same turn. Modern is off until you choose it.</i></p>

## Classic or Modern

**Classic** is how the game starts: the original look and controls (the menu calls them "Original"). **Modern** changes how you see and steer the game, never the rules, and it shows nothing that Classic would hide.

### See more of the map

<img src="docs/screenshots/modern-view.png" alt="The wide picture with a yellow frame around the part that Classic shows">

The yellow frame is what Classic shows. **Picture Size: Wide** fills a wide screen without stretching.

### Move with one click

<table>
<tr><th width="50%">Classic</th><th width="50%">Modern</th></tr>
<tr><td><img src="docs/screenshots/classic-move.png" alt="Pick a way of moving, then steer step by step."></td><td><img src="docs/screenshots/modern-move.png" alt="Point at a spot: dots show the cheapest way, a label its exact cost."></td></tr>
<tr><td>Pick a way of moving, then steer step by step.</td><td>Point at a spot to see the cheapest way and its exact cost. One click walks it.</td></tr>
</table>

<p align="center"><img src="docs/screenshots/modern-walk.gif" alt="The pointer moves over the field, the dotted way and its cost follow, and after one click the person walks around the river"></p>

### End your turn

<table>
<tr><th width="50%">Classic</th><th width="50%">Modern</th></tr>
<tr><td><img src="docs/screenshots/classic-end-turn.png" alt="Commands menu, or the E key."></td><td><img src="docs/screenshots/modern-end-turn.png" alt="A button that also tells you how many people can still move."></td></tr>
<tr><td>Commands menu, or the E key.</td><td>A button that also tells you how many people can still move.</td></tr>
</table>

### Switch any time

<img align="right" width="45%" src="docs/screenshots/game-menu.png" alt="The Game Menu with Picture Size set to Wide and Controls set to Modern">

Press `Esc` for the Game Menu.

- **Picture Size: Wide** for the wide picture
- **Resolution** for the size of the window or picture, up to ultrawide
- **Controls: Modern** for click-to-move, the End Turn button and drawing tools with undo in the Map Builder
- **Scroll Speed** for the screen edges
- **Turn Alerts** for off, banner, or banner and desktop

Use one, both or neither.

<br clear="both">

## New in both styles

<table>
<tr><td width="50%"><img src="docs/screenshots/online-games.png" alt="Your Online Games: a list of games and whose turn it is, with FlagBots, Chat and Rematch buttons"></td><td width="50%"><img src="docs/screenshots/chat.png" alt="A chat with an opponent"></td></tr>
<tr><td><b>Online games.</b> Invite a friend or post an open game. Take your turn when it suits you.</td><td><b>Friends and chat.</b> See who is online, and talk to your friends and your opponents.</td></tr>
<tr><td><img src="docs/screenshots/alert.png" alt="A banner over the board: Ann invites you to a game"></td><td><img src="docs/screenshots/map-builder.png" alt="The Map Builder with a new path and the tool buttons under the map"></td></tr>
<tr><td><b>Alerts.</b> A banner tells you about your turn, a message or an invitation.</td><td><b>Map Builder.</b> The original editor, inside the game. Your own maps can be played online.</td></tr>
</table>

### New to online play?

<table>
<tr><td width="50%"><img src="docs/screenshots/flagbots.png" alt="FlagBots: five training opponents from Easiest to Hardest, each with its own style"></td><td width="50%"><img src="docs/screenshots/online-guide.png" alt="The guide for online play: a box with a blue arrow to the Invite button"></td></tr>
<tr><td><b>FlagBots.</b> Five training opponents, from easiest to hardest. They answer within seconds and see only what their own team sees.</td><td><b>A short guide.</b> It shows new players around the first time they log on. <b>How to play</b> brings it back.</td></tr>
</table>

Games against FlagBots do not count in your stats.

### More for online play

<table>
<tr><td width="50%"><img src="docs/screenshots/player-stats.png" alt="Player Stats of Bob: matches, numbers on the field, you against Bob, latest matches"></td><td width="50%"><img src="docs/screenshots/match-history.png" alt="Match History of Bob: date, opponent, map, turns and result"></td></tr>
<tr><td><b>Player stats.</b> Click a name to see wins, captures and how you do against each other.</td><td><b>Match history.</b> Every finished online match, with its rules and numbers.</td></tr>
<tr><td><img src="docs/screenshots/rematch.png" alt="You WON the game, with OK and Rematch"></td><td><img src="docs/screenshots/online-scenario.png" alt="Carol invites you to a game: the rules and the whole map, with Play and Decline"></td></tr>
<tr><td><b>Rematch.</b> Same opponent, map and rules, one click after the game.</td><td><b>Know before you play.</b> See the rules, the scenario and the map before you accept.</td></tr>
</table>

- **Resign** a match you don't want to finish. It counts as a loss.
- **Claim the win** when your opponent has not moved for 14 days.
- **Download this map** keeps a map from an online game.

Also: display filters with a CRT look, fullscreen, and signed updates from inside the game.

## What stays original

- Rules, menus, sounds and music were checked against the DOS game, pixel for pixel where possible.
- It loads and saves the original `.SV2` games and `.MD2` turn files.
- The shareware versions 1.01, 1.2, 1.3 and 1.4 work too, with their own rules and all the menus of the full game.

## Get started

1. **[Download](https://github.com/MeteorMessGames/CTF-Online/releases)** the game for Windows or Linux and unpack it.
2. **Copy your whole original game** into the folder named `game` beside the program.
3. **Start** `ctf-client`. Pick a name and a password and press **Register** to play online, or press **Single player**. `Esc` opens the Game Menu.

<details>
<summary><b>Which files do I need?</b></summary>

Copy your whole original game folder. It has everything: all 40 maps, the scenarios and the Map Builder.

If the game doesn't start, check that these three are there: `CAPFLAG2.EXE`, `CAPFLAG.BIN` and `BADLAND1.MAP`.

The shareware versions (1.01, 1.2, 1.3 and 1.4) need `CAPTURE.EXE` and `CAPTURE.BIN`. They have one map and no scenarios of their own; map and scenario files you add to the folder can be played too.

</details>

<details>
<summary><b>How does online play work?</b></summary>

You play your turn, and End Turn sends it to our master server. Your opponent then watches a replay of what they could see, and plays theirs. Every turn is checked by replaying it against the rules, so a doctored turn is refused. Every move counts as soon as it is made, so closing the game does not take one back.

</details>

<details>
<summary><b>Build it yourself</b></summary>

```
cd rust
cargo build --release -p ctf-client
```

More in [docs/BUILDING.md](docs/BUILDING.md): Windows builds, tests and what each folder holds.

</details>

## Status

Work in progress. Online play has been tested between two players at a time, not with a crowd. Found a problem? Please open an issue.

## Legal

"Capture the Flag" and the original game belong to their owners. This repository contains no files of the original game; the pictures above show it running with a bought copy. The code is under the MIT licence, except the sound chip emulator (LGPL 2.1 or later). See [LICENSE](LICENSE) and [NOTICES.md](NOTICES.md).
