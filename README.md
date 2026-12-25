<div align="center">

<img src="docs/banner.webp" width="100%" alt="Firstlight: a black cat runs in, sits down and watches the sun rise over violet mountains">

<br><br>

[![Total downloads](https://img.shields.io/github/downloads/imorionoriginal/firstlight/total?style=for-the-badge&label=total%20downloads&labelColor=0a090e&color=a57cff)](https://github.com/imorionoriginal/firstlight/releases)
[![Version](https://img.shields.io/github/v/release/imorionoriginal/firstlight?style=for-the-badge&label=version&labelColor=0a090e&color=6e48b7)](https://github.com/imorionoriginal/firstlight/releases/latest)
[![Stars](https://img.shields.io/github/stars/imorionoriginal/firstlight?style=for-the-badge&label=stars&labelColor=0a090e&color=6e48b7)](https://github.com/imorionoriginal/firstlight/stargazers)
<br>
![Size](https://img.shields.io/badge/size-2.1%20MB-50318b?style=for-the-badge&labelColor=0a090e)
![Pure Rust](https://img.shields.io/badge/pure-Rust-50318b?style=for-the-badge&labelColor=0a090e&logo=rust&logoColor=white)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-50318b?style=for-the-badge&labelColor=0a090e)
[![MIT licence](https://img.shields.io/badge/licence-MIT-50318b?style=for-the-badge&labelColor=0a090e)](LICENSE)

<br>

<a href="https://github.com/imorionoriginal/firstlight/releases/latest/download/Firstlight.exe"><img src="docs/button.png" width="340" alt="Download Firstlight for Windows"></a>

<br><br>

**Firstlight starts Roblox, the Microsoft Store edition and Roblox Studio.**<br>
It keeps them up to date, shows which FastFlags really work, and stays out of the way.

<br>

<img src="docs/stats.png" width="100%" alt="2.1 MB in one file, the window opens in 0.14 seconds, 0.1 seconds from click to Roblox, 8 MB of memory while you play">

<br><br>

<img src="docs/home.png" width="100%" alt="The home page: choose Roblox, Microsoft Store or Studio, press Play, or go back to a recent game">

</div>

<br>

## The sun is the progress bar

<img src="docs/launch.webp" align="right" width="50%" alt="The launch window: the sun rises behind the cat while Roblox downloads">

When Roblox needs an update, the sun comes up as fast as the download runs. When it is up, you are in.

Behind the picture:

- eight connections at once
- packages are unpacked while others still load
- files that did not change are kept
- packages that another launcher already downloaded are reused
- small hotfixes wait until you close the game

<br clear="right">

## Flags that tell the truth

Since September 2025, Roblox only accepts local FastFlags from [its own allowlist](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569). Everything else is ignored without a word on screen.

Firstlight reads the client log after every start and shows the answer next to each flag. One popular list we tried had 280 flags. **Roblox accepted 5 of them.**

<img src="docs/flags.png" width="100%" alt="The flags page: accepted flags have a check mark, refused flags a cross">

## Everything in its place

<table>
<tr>
<td width="50%"><img src="docs/performance.png" alt="Performance page"><br><b>Performance</b><br>Frame limit matched to your display, renderer, textures, edge smoothing, grass, four presets.</td>
<td width="50%"><img src="docs/look.png" alt="Look page"><br><b>Look</b><br>Pixel cursors, your own font, reset sound and mods folder. Every change can be undone.</td>
</tr>
<tr>
<td width="50%"><img src="docs/activity.png" alt="Activity page"><br><b>Activity</b><br>Play time, recent games, where the server is, and one click back into it.</td>
<td width="50%"><img src="docs/settings.png" alt="Settings page"><br><b>Settings</b><br>Choose what website links open, how updates behave, and clean up old versions.</td>
</tr>
</table>

## On your Discord profile

<img src="docs/discord.png" width="100%" alt="Illustration of the Discord status: Firstlight in the main menu, and Firstlight with the name and picture of a game">

Your status reads Firstlight, with the game you are in and its picture. Turn it on under **Activity** and paste the ID of any application from [discord.com/developers](https://discord.com/developers/applications).

## Size and speed

<div align="center">
<img src="docs/size.png" width="760" alt="Size of the program in MB: Firstlight 2.1, Corestrap 12.6, Fishstrap 15.7, Voidstrap 85.2">
</div>

| | Result | How it was measured |
| --- | ---: | --- |
| Program | **2.1 MB** | One file, no runtime to install |
| Click to Roblox | **100 ms** | Median of 5 real starts, 87 to 111 ms |
| Click to Roblox, launch window off | **32 ms** | Median of 8 |
| The same with an online version check | **262 ms** | Median of 8 |
| Window on screen | **143 ms** | Median of 12 |
| Memory while you play | **8 MB** | Tray icon, 0.3 % of one core |
| Memory with the window open | **30 MB** | 3 % of one core for the moving landscape |
| Installing Roblox, 382 MB | **3.0 s** | Packages were already on the PC |
| Installing Studio, 1.2 GB | **8.2 s** | 156 MB of it downloaded |

<details>
<summary>Details and fine print</summary>
<br>

- Ryzen 5 5600, 16 GB of memory, Windows 11, December 2026. A Roblox game was running next to most of the measurements.
- "Click to Roblox" is the time until Firstlight hands over. Roblox's own loading comes after that and is the same with every launcher.
- The version check is skipped if there was one in the last 30 minutes. You can turn that off.
- The two rows with 8 runs used a small stand-in program instead of Roblox, so they show Firstlight alone. The install times are single runs and depend on your connection and disk.
- Sizes of the others: release files of Corestrap 2.12.0 and Fishstrap 3.3.1, and the installed program of Voidstrap 1.0.4.7, which is discontinued. 1 MB is 1,000,000 bytes.

</details>

## Install

1. [Download Firstlight.exe](https://github.com/imorionoriginal/firstlight/releases/latest/download/Firstlight.exe) and open it.
2. Choose which links it should open and press **Install Firstlight**.
3. Press **Play**, here or on roblox.com.

It installs into your user folder and needs no administrator rights. Uninstalling gives every link back to the program that had it before.

> [!NOTE]
> The file is not signed, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**. Each release lists its SHA-256 checksum, and you can also [build it yourself](#build-it-yourself).

## Questions

<details>
<summary><b>Does it change Roblox?</b></summary>
<br>
It never injects anything, never reads Roblox's memory and closes its process handles right after the start. Cursors, fonts and sounds are files laid over the installed copy, and they can be undone. No third-party launcher can promise how Roblox will treat such tools in the future.
</details>

<details>
<summary><b>Can I run several accounts at once?</b></summary>
<br>
No. Roblox added measures against it, and working around them could put your account at risk.
</details>

<details>
<summary><b>What works with the Microsoft Store edition?</b></summary>
<br>
Starting it, website links, frame limit, quality, volume, mouse settings, activity and Discord. Flags and mods do not, because Windows protects its folder.
</details>

<details>
<summary><b>What leaves my PC?</b></summary>
<br>
Requests to Roblox for versions, packages, game names and icons. The address of the game server goes to ipinfo.io to find its city, unless you turn that off. There is no telemetry and no account.
</details>

<details>
<summary><b>Where is my data?</b></summary>
<br>
In <code>%LOCALAPPDATA%\Firstlight</code>: settings, flags, history, installed versions, mods and logs. Everything is readable JSON.
</details>

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio Build Tools with a Windows SDK.

```
git clone https://github.com/imorionoriginal/firstlight
cd firstlight
cargo build --release
```

`cargo test` runs the tests. `cargo build --features preview` adds commands that render pages and pictures to files; every picture on this page was made that way or put together from them.

<details>
<summary>Variables for testing</summary>
<br>

| Variable | Meaning |
| --- | --- |
| `FIRSTLIGHT_HOME` | Portable mode: all data in this folder, the registry is left alone |
| `FIRSTLIGHT_LOCALAPPDATA` | Another folder instead of `%LOCALAPPDATA%` |
| `FIRSTLIGHT_DISCORD_PIPE` | Another pipe name than `discord-ipc` |
| `FIRSTLIGHT_OFFSCREEN` | Open the window outside of the desktop |

</details>

<br>

<div align="center">

<img src="docs/kuro.webp" width="504" alt="Kuro the cat looks at you, gets petted and falls asleep">

**This is Kuro.** He lives in the window and likes to be petted.

<br>

<sub>MIT licence. Firstlight is not affiliated with, endorsed by or connected to Roblox Corporation.<br>Roblox is a trademark of Roblox Corporation.</sub>

</div>
