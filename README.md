# Palmetto

**A single-player game mod for GTA VI (Xbox build 1.0.2.1) on PC: a trainer and mod menu that never edits your game files.**

One of the first true trainers for the GTA VI PC port. Palmetto is written in **Rust**: the injector, the patcher, the mod runtime and the trainer itself. Only the look of the menu is a small Haxe movie. It runs natively inside the game, calls the game's own functions and draws its menu with the game's own UI. It isn't a memory-editing cheat table or an overlay on top of the game.

Palmetto never changes the game's own files: the game exe and its data stay exactly as they are. The only things it writes are its own log and settings (`palmetto.log` and `mods\palmetto`). It loads into the game's memory while the game is running and is gone as soon as you close the game, or sooner with `--remove`. There's nothing to patch, nothing to reinstall, and nothing to undo.

It isn't tied to any one runtime either. It finds the game by scanning running processes for the game image itself, so it works with any runtime that runs this build. Press **F4** in game to open the menu.

### Two versions: DLL and EXE

Palmetto comes in two versions. Both carry the same trainer; they only differ in how it gets into the game.

| | How it loads | Best for |
|---|---|---|
| **`Palmetto.dll`** | Put it in your runtime's `mods` folder (for VODKA, the `mods` folder beside `vodka.exe`). The runtime loads it with the game, and it hooks in by itself once the game is ready. Nothing to run, nothing to time. Its log is `Palmetto.log` beside the DLL. | Runtimes with a native mod loader, such as VODKA and Larp |
| **`Palmetto.exe`** | Run it while the game is running (or `--auto` before launch). It finds the game and hooks in from outside. | Any runtime, and swapping a new build into a game that's already running |

Use one or the other. If both run, the second one sees Palmetto is already in the game and leaves it alone.

---

## Features

| Page | What it does |
|---|---|
| **Player** | Invincible, bulletproof, fireproof, explosion-proof, no fall damage, no ragdoll, infinite ammo, infinite stamina, fast run, noclip, first person, heal, body armour, fill wallet / infinite cash (up to the $20,000 wallet cap), remove cash, get unstuck |
| **Character** | Play as Jason, Lucia or Mandy, then back to yourself; take off / put back clothes, clothes editor; save the person nearest you |
| **Vehicle** | Spawn any vehicle the game has by name (you're put in it), repair & clean, flip upright, boost, indestructible vehicle, engine on/off, power multiplier, get in the nearest vehicle |
| **Weapons** | Give any weapon you can carry by name, give explosives, refill ammo, remove all weapons |
| **Teleport** | To the waypoint (in your vehicle if you're in one), forward 10 m, up 50 m, save and forget your own spots |
| **Police** | Never wanted, no police, clear stars, clean criminal record, criminal status |
| **World** | Morning / noon / evening / night, freeze time, weather, slow motion, time speed, traffic, rain, lightning |
| **Story & missions** | Skip mission, skip checkpoint on fail, skip cutscene, relationship status |
| **People** | Everyone flees, kill everyone nearby, clear area, No NPCs |
| **Credits** | Who made Palmetto, with profile pictures |
| **Unload Palmetto** | Puts back what the trainer changed and stops it |

### Screenshots

![Main menu](screenshots/main-menu.webp)

| | |
|---|---|
| ![Player](screenshots/player.webp) | ![Character](screenshots/character.webp) |
| ![Vehicle](screenshots/vehicle.webp) | ![Weapons](screenshots/weapons.webp) |
| ![Teleport](screenshots/teleport.webp) | ![Police](screenshots/police.webp) |
| ![World](screenshots/world.webp) | ![Story & missions](screenshots/story.webp) |
| ![People](screenshots/people.webp) | |

### Hotkeys (default)

| Key | Action |
|---|---|
| `F4` (or RB + D-pad left) | Open / close the menu |
| `F5` | Spawn vehicle |
| `F6` | Give weapons |
| `F7` | Clear wanted level |
| `F8` | Never wanted |
| `F9` | Invincible |
| `F10` | Spawn companion |
| `F11` | Place prop |
| `F12` | Log nearby people, vehicles and objects |
| `Shift+F12` | Show what's straight ahead |
| `Ctrl+F12` | Snapshot your character's state for bug reports (press twice: before and after) |

To rebind a key, put a `palmetto.toml` next to the game (see `mods/examples/trainer/palmetto.toml` for every option).

---

## Quick start

**DLL (VODKA, Larp):**

1. Download `Palmetto.dll` from **Releases**, or build it yourself (below).
2. Put it in the runtime's `mods` folder and start the game as usual.
3. In game, press **F4**.

**EXE (any runtime):**

1. Download `Palmetto.exe` from **Releases**, or build it yourself (below).
2. Start the game with the runtime you use.
3. Run `Palmetto.exe`. It finds the game, waits until it has loaded, then hooks in.
4. In game, press **F4**.

**Auto-hook:** run `Palmetto.exe --auto` before or during launch. It runs with no window, waits for the game to appear, and hooks automatically, with no timing needed. A game it has already hooked is left alone. If Windows hides which game file is running (for example after an F1 restart), set `PALMETTO_GAME` to the path of `game_scarlett_master.exe`.

> If the game runs as administrator, Palmetto has to run as administrator too.

Palmetto writes a log to `palmetto.log` in the game folder.

### Removing it

| | |
|---|---|
| **Unload Palmetto** (in the menu) | Turns off what the trainer switched on and stops the menu |
| `Palmetto.exe --remove` | Takes Palmetto completely out of the running game: the game's own code is put back where the hook was, and the trainer is never called again |
| `Palmetto.exe --remove --purge` | The same, and also deletes Palmetto's files from the game folder (`palmetto.log`, `palmetto.toml`, `mods\palmetto`) |

For a clean removal, choose **Unload Palmetto** in the menu first, then run `--remove`. Because Palmetto lives only in memory, closing the game removes it too.

Using the DLL? Delete `Palmetto.dll` from the runtime's `mods` folder and it won't load next time you start the game.

### Antivirus warnings

A few antivirus engines flag `Palmetto.exe`. These are false positives. Each release links its VirusTotal scan.

To work without editing any game files, Palmetto hooks into the game's process while it's running. It places the trainer in the game's memory and connects it to the game's code. Antivirus engines watch for that behaviour because malware uses it too, so a trainer that works this way is expected to set off a few of them.

You don't have to take our word for it. There are three ways to check for yourself:

1. **Look at the VirusTotal report** linked on the release. The detection names are generic or heuristic labels like "HackTool", "Injector" or "Gen". That means "this program changes another program's memory", not a match for known malware. The *Behavior* tab shows what the exe actually does when it runs.
2. **Read the source.** Everything Palmetto does is in this repository. The part that hooks into the game is [`crates/palmetto-inject/src/lib.rs`](crates/palmetto-inject/src/lib.rs) (the DLL's entry point is [`crates/palmetto-native/src/lib.rs`](crates/palmetto-native/src/lib.rs)), and the trainer itself is [`mods/examples/trainer/src/lib.rs`](mods/examples/trainer/src/lib.rs).
3. **Build it yourself.** Follow [Building from source](#building-from-source) below and use your own `Palmetto.exe` instead of the download.

If your antivirus removes or blocks Palmetto, add an exception for `Palmetto.exe`, but only for a copy from this repository's Releases page or one you built yourself. Each release lists the SHA-256 of its exe, so you can confirm you have that exact build.

---

## Building from source

### Requirements

- Windows 10 or 11, x64
- [Rust](https://rustup.rs) (stable)
- [Build Tools for Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with the **Desktop development with C++** workload

### Build

```powershell
.\build.ps1
```

The finished `Palmetto.exe` and `Palmetto.dll` end up in `dist\`. Each is self-contained and needs no other files.

| Option | |
|---|---|
| `-Clean` | Remove earlier build output first |
| `-DebugBuild` | Unoptimised build (compiles faster, runs slower in game) |

The script adds the Rust `x86_64-pc-windows-msvc` target if it's missing. It builds the trainer, then builds `Palmetto.exe` and `Palmetto.dll` with the trainer embedded.

### Layout

```
crates/palmetto-inject Palmetto.exe, and the injector both versions share: finds the game and links the trainer in
crates/palmetto-native Palmetto.dll: the native mod a runtime loads; links the trainer in from inside the game
crates/palmetto-patch  links mods into the game image (used by the injector)
crates/palmetto        the mod API (player, vehicles, world, story, scripts, menu)
crates/palmetto-rt     low-level runtime the API is built on
crates/palmetto-layout the game's layout tables for this build
mods/examples/trainer  the trainer itself (every menu page)
mods/examples/*        more example mods
```

---

## Credits

| | |
|---|---|
| <img src="assets/ipontech.webp" alt="Ipontech" width="96"> | **Ipontech**: creator; designed and coded Palmetto |
| <img src="assets/claude.webp" alt="Claude" width="96"> | **Claude** (Anthropic): code and patching |

<sub>Built on Z-ROX: the injector, patcher, mod runtime, layout tables and original trainer come from the Z-ROX project. Thanks to the Z-ROX authors and contributors. Menu fonts: Barlow Condensed (SIL OFL) and DejaVu Sans.</sub>

---

## License

Copyright (C) 2026 Ipontech. Based on Z-ROX, copyright its authors.

Palmetto is free software under the **GNU General Public License v3.0 or later**, the same license as Z-ROX. See [`LICENSE`](LICENSE).

**You can** use it, study it, learn from it, change it and share your own versions.
**You must** keep it under the GPL, publish the source of any version you share, and keep the credits below.

### Attribution (additional term under GPLv3 section 7(b))

Any copy or modified version of Palmetto, in source or built form, must keep the author credits visibly:

- **"Palmetto by Ipontech"** and **"Built on Z-ROX"**, in the README or documentation of the copy, **and**
- the in-game **Credits** page, or an equivalent page in its menu, if the copy has a menu.

You may rename a modified version, but you must still credit Ipontech and Z-ROX as above.

## Changelog

### v1.1.0

- **New: `Palmetto.dll`.** Palmetto now also comes as a native mod. Drop it in VODKA's or Larp's `mods` folder and it loads with the game and hooks in by itself, with no exe to run. It logs to `Palmetto.log` beside the DLL. `Palmetto.exe` still works as before.
- **New: Give explosives** (Weapons page). Gives you every grenade, sticky bomb and charge you can carry, at full ammo. Handy for blowing safes.
- **New: Remove cash** (Player page). Takes $100, $1,000 or $5,000 out of your wallet, or empties it. Turn off Infinite cash first or it fills back up.
- **New: Get unstuck.** Stops whatever has you stuck, like a car you can't get into or out of.
- **New: `Ctrl+F12` snapshot.** For bug reports: the first press saves your character's state, the next one logs what changed to `palmetto.log`.
- **Removed: bodyguards.** The Spawn bodyguard and Dismiss bodyguards rows are gone from the People page.
- **Fixed: stuck after spawning a vehicle.** Spawning a car (F5 or the Vehicle page) could leave you frozen in the seat, unable to move until you switched character and back. Palmetto now waits until the car's physics are ready before putting you in the driver's seat. If the car isn't ready in time, it tells you to get in yourself.

## Known issues

Palmetto is a work in progress, so **expect bugs**. Some things to know:

- **Don't save while playing as another character.** The Character page swaps you into a lookalike, not the game's own character switch. Saving like that can leave the story stuck, for example with the other protagonist missing and no missions showing. Choose **Yourself** before you save.
- Some options need their models loaded first. A vehicle or person that isn't nearby can take a few seconds to appear, or fail with a message.
- Skip mission and skip checkpoint patch the game's mission scripts in memory. If a mission behaves oddly afterwards, reload the last save.
- Cash is capped at the game's own $20,000 wallet limit.
- If the game runs as administrator, Palmetto has to as well, or it can't find the game.

Found a bug? Open an issue with `palmetto.log` from the game folder and the steps that cause it.

## Disclaimer

For **single-player** use with your own copy of the game. Don't use it online. Palmetto isn't affiliated with or endorsed by Rockstar Games or Take-Two Interactive. It comes with no warranty (see the GPL). Use it at your own risk, and **back up your saves** before you try it.
