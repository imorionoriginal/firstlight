# Firstlight

A fast, minimal Roblox launcher for Windows. Pure Rust, one 2 MB file, no runtime to install.

![Home](docs/home.png)

![The launch window is a sunrise, the sun is the progress bar](docs/launch.png)

## What it does

- **Three ways in:** Roblox managed by Firstlight, the Microsoft Store edition, and Roblox Studio.
- **Quick updates:** eight parallel connections, unpacking while downloading, unchanged packages hard-linked from the installed version, and package caches of other launchers reused.
- **Honest FastFlags:** Roblox only accepts flags on its allowlist. Firstlight reads the client log after each start and shows which flags were accepted and which were refused.
- **Real settings:** frame limit, quality, volume and mouse in Roblox's own settings file (all editions). Renderer, textures, edge smoothing, grass and more through allowlisted flags.
- **Look:** pixel cursors, custom font, custom reset sound, a mods folder. Everything can be undone.
- **Activity:** recently played, one-click rejoin, server location, play time.
- **Discord:** the status reads Firstlight, with the game and its picture. It needs the ID of any Discord application of yours.

## What it leaves out on purpose

- **Running several clients at once.** Roblox added measures against it, and working around them can put an account at risk.
- **"RAM cleaners" and "FPS unlock" flags.** They do nothing in the current client.

It never injects into Roblox, never reads its memory and closes its process handles right after the start.

## Build

```
cargo build --release
```

`cargo build --features preview` adds developer commands such as `--page home out.png`.

| Variable | Meaning |
| --- | --- |
| `FIRSTLIGHT_HOME` | Portable mode: keep all data in this folder and leave the registry alone |
| `FIRSTLIGHT_LOCALAPPDATA` | Use a different folder instead of `%LOCALAPPDATA%` (tests) |
| `FIRSTLIGHT_DISCORD_PIPE` | Different pipe name than `discord-ipc` (tests) |
| `FIRSTLIGHT_OFFSCREEN` | Open the window outside of the desktop (tests) |

## Data

Everything is in `%LOCALAPPDATA%\Firstlight`: `settings.json`, `flags.json`, `history.json`, `versions`, `mods`, `logs`.

What leaves the PC: requests to Roblox (versions, packages, game names and icons), the address of the game server to ipinfo.io if "Show where the server is" is on. The Discord status only goes to the Discord app on your PC.

Not affiliated with Roblox Corporation. MIT licence.
