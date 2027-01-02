<p align="center">
  <img src="assets/logo.png" alt="Hermium logo: a white wing on a green background" width="160">
</p>

# Hermium

[![CI](https://github.com/Novoah/Hermium/actions/workflows/ci.yml/badge.svg)](https://github.com/Novoah/Hermium/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2011-informational)
![Rust 1.100](https://img.shields.io/badge/rust-1.100-orange.svg)

Lightweight, open-source instant replay for Windows. Clip your best gaming moments with low RAM use. No accounts, no social feed, just clips.

> **Status:** early development, and it works best with an NVIDIA card. Instant replay works, with the sound
> of your PC and, if you want, your microphone. See [what has been tested](#what-has-been-tested).

## Features

- [x] Record the screen with Windows Graphics Capture (nothing is injected into games)
- [x] Automatic game detection: records only while a game from a simple, community-editable [list](games.json) is running
- [x] Hardware encoding on NVIDIA graphics cards (NVENC)
- [x] No NVIDIA card? Then your processor makes the video, up to 720p at 60 fps or 1080p at 30 fps
- [x] Instant replay: press a hotkey to save the last 30 seconds, instantly (no re-encoding)
- [x] Long recordings: start and stop one with a hotkey, for example for a whole match (off until you choose a key)
- [x] Tray icon with a menu: save a clip, open the last clip, your clips, trim or shrink the last clip, open the clips folder or the settings, quit
- [x] Point at the tray icon to see what is recorded and how many seconds are ready to save
- [x] Settings window, opened from the tray icon
- [x] Tells you when there is a new version (off until you turn it on)
- [x] Trim the start and end off the last clip, or take out parts of its middle, without losing quality
- [x] Shrink the last clip to fit Discord's free limit of 20 MB, with one click in the tray menu, or shrink and copy it with a hotkey (off until you choose a key)
- [x] Low memory: about 55 MB in total while recording at 1080p, 70 MB at 1440p and 110 MB in 4K. See [the table](#how-much-memory-it-uses)
- [x] Choose clip length, hotkey, fps, quality and monitor
- [ ] AMD (AMF) and Intel (QuickSync) hardware encoding
- [x] Sound: clips have the sound of your PC (the game and everything else you hear)
- [x] Microphone on its own track (off until you choose one), and a hotkey to turn it off and on
- [x] Clip list: see all your clips with a picture, and play, trim, shrink, rename or delete them (with **Undo**), and mark your favorites. **Screenshots** at the top shows your screenshots instead
- [x] Clips in your screen's shape (no black bars on ultrawide), or a shape you choose (16:9 or 4:3)
- [x] Choose the screen to record by its name and size in the settings window
- [x] Screenshot hotkey that saves a PNG of the screen

No accounts, no social feed, no uploads.

The full plan is in [ROADMAP.md](ROADMAP.md).

## How much memory it uses

The highest numbers we measured, for Hermium and everything it starts, like FFmpeg:

| | 1080p | 1440p | 4K |
| --- | ---: | ---: | ---: |
| Before a recording | 2 MB | 2 MB | 2 MB |
| **While recording** | **54 MB** | **68 MB** | **109 MB** |
| Saving a clip while recording | 63 MB | 78 MB | 119 MB |
| After a recording | 2 MB | 2 MB | 2 MB |
| Trim playing a clip, not recording | 69 MB | 79 MB | 113 MB |
| Trim playing a clip while recording | 121 MB | 144 MB | 220 MB |

Our own limit is 150 MB. The one known exception is Trim playing a 4K clip while Hermium records. Clips from beta 6 and
older need more memory to play, up to 263 MB. Trim gives it back when you close it.

Measured on 31 December 2026 with Windows 11 and an RTX 5060 Ti: 60 fps, H.264, 20, 30 and 60 Mbps, without a
microphone. The screen was 1080p, so the picture was scaled up to 1440p and 4K. We haven't tried a real 4K screen yet.

In a real game on another PC, with both apps set as close as we could, Hermium used 53 MB on average and Medal
959 MB. [How much RAM Hermium uses](docs/ram.md) has all the numbers, and how to measure it yourself.

## Requirements

- Windows 11 is recommended. Windows 10 (version 2004 or newer) may work too, but we haven't tested it, and
  Microsoft has ended its support
- An NVIDIA graphics card is best (AMD and Intel support is planned). Without one, your processor makes the
  video: always H.264, and at most 720p at 60 fps or 1080p at 30 fps. That is more work for your PC, so a
  game can run slower
- Windows N editions without an NVIDIA card also need Microsoft's free Media Feature Pack

Do you have an NVIDIA card, and does Hermium still say "No NVIDIA encoder found"? Update its driver.

### What has been tested

Hermium is tested on Windows 11 with RTX 50 series cards, on 1080p and 1440p screens, also with two
screens (one of them turned on its side) and with Windows scaling at 125%. The processor fallback was also
tested on a gaming laptop with an i7-10750H. The game we tested the most is VALORANT, with sound, the
microphone and also in exclusive fullscreen. We also checked that recording
starts by itself in Aimlabs, Apex Legends, Attack on Titan 3, Bloons TD 6, BOMBANANA, Call of Duty: Modern
Warfare, Chained Together, Counter-Strike 2, Dead by Daylight, FINAL FANTASY VII REMAKE INTERGRADE, HITMAN World
of Assassination, LEGO Batman: Legacy of the Dark Knight, Madrun, osu!, Overwatch 2, PEAK, Roblox, Stick Fight:
The Game and Terraria.

Not tested yet:

- Windows 10, and older NVIDIA cards
- A PC without an NVIDIA card at all. We only tested PCs where the card was turned off or hidden from Hermium
- A real ultrawide or 16:10 screen. We only tried such a size by changing the resolution in Windows
- The other games in [games.json](games.json)
- Playing a real game for an hour or more (two hours on the desktop worked), and saving clips longer than
  ten minutes. A clip of ten minutes from the desktop worked. Saving it took 14 seconds
- A game at more than 120 frames per second. Recording at 144 and 240 worked on the desktop
- Unplugging the microphone while recording, and Bluetooth headsets

Did you try one of these? Please tell us in the [beta test](https://github.com/Novoah/Hermium/issues/55).

## Installing

1. Download `hermium-<version>-setup.exe` from [Releases](https://github.com/Novoah/Hermium/releases).
   It includes FFmpeg, so you don't need to install anything else.
2. Run it. It installs for your user only and doesn't need admin rights.
3. The installer isn't signed, so Windows may show "Windows protected your PC". Click
   **More info**, check that the file is the one you downloaded, then click **Run anyway**.
   If Smart App Control is on, Windows blocks Hermium, because it isn't signed.
4. Start Hermium from the Start menu. Its icon appears next to the clock, maybe behind the small arrow.
5. Start a game from [games.json](games.json), play for a moment and press **Alt+F8**. That saves the last
   30 seconds to `Videos\Hermium`, in a folder with the name of the game.

Is your game not on the list? Right-click the icon, choose **Open settings**, add the game under **Games**
and press **Save**.

To check the download, compare its SHA-256 with `SHA256SUMS.txt` on the release page:

```powershell
Get-FileHash .\hermium-0.1.0-beta.6-setup.exe
```

[CODE_SIGNING.md](CODE_SIGNING.md) shows how to check that GitHub built it from this code.

Uninstalling (Windows Settings, Apps) removes Hermium but never your clips.

Hermium includes code and fonts made by other people. Their licences are in
`THIRD-PARTY-LICENSES.txt` and `Rust-LICENSES.html`, in the folder Hermium is installed in.

## Running it from source

1. Install [Rust](https://rustup.rs). On Windows this also needs the Microsoft C++ Build Tools.
2. Install [FFmpeg](https://ffmpeg.org) 8.1 or newer, for example `winget install Gyan.FFmpeg`.
3. Install [Git](https://git-scm.com), for example with `winget install Git.Git`.
4. Open a new terminal, so it can find what you just installed, and run:

   ```
   git clone https://github.com/Novoah/Hermium.git
   cd Hermium
   cargo run
   ```

Hermium now waits for a game from [games.json](games.json) and records while it runs.
If your game is not on the list, add it with the `extra_games` setting below. Press **Alt+F8** to save the last 30 seconds
to a folder for that game in `Videos\Hermium`. To quit, use the tray icon or press **Ctrl+C** in the terminal.

Only `cargo run` keeps a terminal open. The release build (and so the installed Hermium) has no
window of its own, and shows a message box if something makes it stop.

While it runs, Hermium keeps only enough video and sound for your longest clip in
`%LOCALAPPDATA%\Hermium\buffer`. It throws the oldest part away, so that folder stops growing.

### Building the installer

`.\installer\build.ps1` builds a Windows installer that bundles FFmpeg, installs for the
current user without admin rights, and never deletes your clips when uninstalled.
It needs [Inno Setup](https://jrsoftware.org/isinfo.php) 6.3 or newer. See [docs/installer.md](docs/installer.md).

## Settings

The first time you run Hermium it creates `%APPDATA%\Hermium\settings.json`.
Right-click the tray icon and choose **Open settings** to change them in a window. You can also edit the
file with Notepad. Hermium uses new settings within a few seconds. If you change the clip length,
the video, the PC's sound or the microphone, the recording starts again, so the last seconds before that
can't be saved. Changing only the microphone volume doesn't do that.

| Setting         | Default            | What it does                                         |
| --------------- | ------------------ | ---------------------------------------------------- |
| `clip_seconds`  | `30`               | How many seconds a saved clip contains (1 to 3600)   |
| `hotkey`        | `Alt+F8`           | Shortcut that saves a clip, like `Ctrl+Shift+S` or `F9`. `Mouse4` and `Mouse5` are the side buttons of a mouse. The game notices those too, so pick one it doesn't use. They don't work while a program that runs as administrator is in front. Buttons of an Xbox, PS5 or PS4 controller work too, best two together, like `PadView+PadRB`: `PadA`, `PadB`, `PadX`, `PadY`, `PadLB`, `PadRB`, `PadLS` and `PadRS` (press a stick), `PadView`, `PadMenu`, `PadUp`, `PadDown`, `PadLeft` and `PadRight`. Don't use a button alone if it is also part of another hotkey: with `PadView` and `PadView+PadRB`, pressing View first does both. On a PlayStation controller, `PadA` is cross, `PadB` circle, `PadX` square and `PadY` triangle, `PadLB` and `PadRB` are L1 and R1, `PadView` is Create (Share on PS4) and `PadMenu` is Options |
| `hold_seconds`  | `0`                | Holding the clip hotkey for half a second saves this many seconds instead, for example `120` (up to 3600). Tapping it still saves `clip_seconds`. `0` turns this off. Like a long extra hotkey, it takes disk space, not RAM. Also in the settings window |
| `screenshot_hotkey` | `Alt+F7`       | Shortcut that saves a PNG screenshot; `""` turns it off |
| `switch_hotkey` | `""`               | Shortcut that records the game in front right away, if another game is recorded. Without it, Hermium waits until a game has been in front for 20 seconds. `""` turns it off |
| `record_hotkey` | `""`               | Shortcut that starts a long recording, for example of a whole match, and stops it again. You can still save clips in between. It also stops by itself when the game closes, when Hermium starts to record something else (another game, or your screen with `desktop_mode`), when you quit Hermium, and before the disk is full. The video is in your clips folder a minute or two later, and `storage_limit_gb` never deletes it. While it runs, an hour at Standard quality takes about 6 GB on the disk with Windows, and 0.7 GB more with a microphone. Saving needs that much again for a moment, on the disk with your clips. `""` turns it off |
| `record_session` | `false`           | `true` starts a long recording by itself whenever a listed game starts, and saves it when the game closes. With `record_hotkey` you can still stop it earlier. Every session stays until you delete it, and an hour at Standard quality is about 6 GB, so keep an eye on your disk |
| `bookmark_hotkey` | `""`             | Shortcut that marks a moment while a long recording runs. The trim window shows it on the timeline: click it to go there, or press B for the next one. In the video, every bookmark is a chapter, so other players that show chapters, like VLC, can jump to it too. `""` turns it off |
| `pause_hotkey`  | `""`               | Shortcut that pauses the recording, and goes on with it when you press it again. What was recorded before can still be saved. A long recording ends when you pause. After Hermium starts again, it always records. `""` turns it off |
| `copy_hotkey`   | `""`               | Shortcut that copies the last clip, so you can paste it in Discord with Ctrl+V. If it is bigger than `upload_limit_mb`, Hermium shrinks it first, which takes a few seconds. `""` turns it off |
| `microphone_hotkey` | `""`            | Shortcut that turns the microphone off, and on again when you press it again. While it is off, Hermium closes it, so your clips are silent there. It only changes your clips: in Discord and in the game, your friends still hear you. After Hermium starts again, the microphone is on. It needs a `microphone`. `""` turns it off |
| `extra_hotkeys` | `[]`               | More clip hotkeys, each with its own length, for example `[{ "hotkey": "Alt+F6", "seconds": 15 }]`. Hermium keeps enough recording for the longest one. That takes disk space, not RAM: an hour (`3600`) at Standard quality is about 6 GB, or 7 GB with a microphone. Avoid keys other apps already use, like Alt+F9 and Alt+F10 (NVIDIA's overlay). Also in the settings window |
| `game_detection` | `true`            | Record only while a listed game is running; `false` records all the time. If two of them are open, Hermium switches to the one that has been in front for 20 seconds |
| `desktop_mode`  | `false`            | `true` records your screen while no listed game is running, and the game once one starts. The recording starts again at every change, so save a clip of a game before you close it |
| `extra_games`   | `[]`               | Your own games, by program name, like `["MyGame.exe"]` (see Task Manager, Details tab) |
| `ask_about_games` | `true`           | Ask about a program that isn't on the list and filled your whole screen for 3 minutes, in a popup after you left it. Hermium asks once for each program, and never while you play. It only looks at the name and the size of the window in front. The answer is in the settings window, under Games |
| `per_game`      | `[]`               | Games with their own `clip_seconds` or `quality_preset`, for example `[{ "game": "VALORANT", "clip_seconds": 60, "quality_preset": "high" }]`. What you leave out stays like your normal settings. `game` is the name of the game's folder in your clips folder. Hermium tells you if it doesn't know the game |
| `quality_preset` | `standard`        | `low` (720p, 30 fps, 5 Mbps), `standard` (1080p, 60 fps, 12 Mbps), `high` (screen size, 60 fps, 30 Mbps) or `custom` |
| `resolution`    | `native`           | Custom only: how many pixels high, `native` (your screen's size), `720p`, `1080p`, `1440p` or `2160p`. With `h264`, a clip is at most 4096 pixels wide, so on a wider screen, like 5120 x 1440, it gets smaller but keeps its shape. `h265` and `av1` can be wider, on an NVIDIA card |
| `aspect_ratio`  | `match`            | Shape of clips: `match` (your screen's shape, so no black bars; 1080p on a 3440 x 1440 screen is 2580 x 1080), `16:9`, `4:3` or `stretched`. With `stretched`, nothing is cut off, and a narrower picture gets as wide as 16:9, for games you play in a stretched resolution like 1280 x 960. Of the other two, a shape that isn't your screen's cuts the same amount off both sides, or off the top and the bottom |
| `fps`           | `60`               | Custom only: frames per second (1 to 240)            |
| `bitrate_mbps`  | `20`               | Custom only: megabits per second (1 to 200); more is sharper and bigger |
| `frame_rate_mode` | `constant`       | `constant` (best for editing) or `variable` (smaller files when little moves) |
| `show_cursor`   | `true`             | Show the mouse pointer in recordings                 |
| `look`          | `gray`             | The colors of Hermium's windows and popups: `gray` (space gray and wing green), `ink` (ink blue and wing green), `pine` (deep pine and white wing) or `plum` (plum and honey). `black` from older versions means `gray` now |
| `show_popups`   | `true`             | Show small popups, like "Clip saved", on the recorded screen. Windows' Do Not Disturb doesn't hide them; `false` turns them off. In a game in real (exclusive) fullscreen you only hear a ding when a clip or screenshot is saved, or the Windows error sound if saving failed, because a popup would minimize the game. They are left out of recordings |
| `clip_sound`    | `true`             | Ding in a game in real fullscreen when a clip or screenshot is saved, because the popup can't be shown there. `false` turns the ding off. It needs `show_popups` on. It doesn't change the Windows error sound, which plays there when saving failed |
| `ding_volume`   | `100`              | How loud that ding is, in percent, from 0 (silent) to 200. 100 is as loud as Windows plays it. It is also for the sound when saving failed, and for the ding when a clip is shrunk |
| `codec`         | `h264`             | Video format: `h264` (plays everywhere), `h265` (often smaller files; some Apple and older devices may not play it), `av1` (newest; needs RTX 40 or newer, and some apps can't play it yet) |
| `game_sound`    | `true`             | Record the sound of your PC: the game, but also music and voice chat. `false` makes clips without sound |
| `pc_sound`      | `everything`       | Which sound of your PC: `everything` you hear, `no_discord` to leave the Discord app out, so your friends are not in your clips, or `only_game` for just the game, without music and voice chat. The last two need Windows 11: on an older Windows, clips can miss the PC sound, and Hermium tells you why. Discord in a browser is only left out with `only_game`. With `no_discord`, while Discord is open, clips have the sound of all your speakers and headsets, not only of the one Windows uses. With `only_game`, voice chat inside the game stays in your clips, and without a game, Hermium records everything you hear. It tells you if it hears nothing from the game for a minute |
| `microphone`    | `""`               | Record your voice: `"default"` for the microphone Windows uses, `"calls"` for the one Windows uses for calls (it can be a different one), or its name. `""` means off. The first track of a clip then has everything together, and the PC and your microphone also get their own track |
| `microphone_volume` | `100`         | How loud your microphone is in clips, in percent (0 to 1000). `200` is twice as strong. Counts from the next clip you save |
| `monitor`       | `0`                | Which screen: 0 is your main one, 1 the next, and so on. If there is no screen with that number, the main one. The settings window shows each screen's name and size |
| `output_folder` | `Videos\Hermium`   | Where videos are saved (use `\\` between folders). Every game gets its own folder in it, like `Videos\Hermium\VALORANT` |
| `clip_name`     | `{game} {date} {time}` | What new clips are called. Hermium fills in `{game}`, `{date}` and `{time}`, and the rest stays as you write it, like `My {game} clip {date} {time}`. `{date}` and `{time}` are always needed, so every clip gets its own name |
| `start_with_windows` | `false`       | `true` starts Hermium when you sign in to Windows    |
| `tell_new_version` | `false`         | `true` looks on GitHub once a day for a new version. If there is one, you see a popup once, and the tray menu gets a line that opens the page to download it. Hermium never downloads or installs it by itself. It sends nothing about you or your clips, but like every website, GitHub sees your IP address. With `false`, Hermium never goes online by itself |
| `upload_limit_mb` | `20`             | **Shrink last clip for Discord** in the tray menu makes a file of at most this size (1 to 1000). [Discord allows](https://support.discord.com/hc/en-us/articles/25444343291031-File-Attachments-FAQ) 20 MB for free, 50 MB with Nitro Basic and up to 1 GB with Nitro |
| `storage_limit_gb` | `0`           | When you save a clip and all clips together are over this many gigabytes, the oldest ones are **deleted for good**, not moved to the Recycle Bin (up to 10000; `0` means no limit). Your favorites and clips you renamed don't count and always stay, and so do screenshots and videos from other programs. Hermium keeps a list of its clips for this, in the hidden file `hermium-clips.txt` in your clips folder |

## If something goes wrong

Hermium keeps a log of what it does in `%LOCALAPPDATA%\Hermium\hermium.log`. Right-click the tray icon,
choose **Open settings**, and press **Open log folder** to find it. Then
[open a bug report](https://github.com/Novoah/Hermium/issues/new/choose) and add the file. **Copy for a report**,
next to it, copies what we need to know about your PC, like your graphics card and your version of Windows.

Hermium never sends the log anywhere. Bug reports are public, so your Windows user folder is written as
`%USERPROFILE%`. The log does have the names of your games, clips and microphone in it, so read it before you
share it.

## Contributing

Contributions are welcome, including from beginners. See [CONTRIBUTING.md](CONTRIBUTING.md)
to get started, and please follow the [Code of Conduct](CODE_OF_CONDUCT.md).
To report a security problem, see [SECURITY.md](SECURITY.md).

## Code signing policy

Hermium's releases are not signed right now. What is in them, how they are made, and what Hermium does
with your data: [Code signing policy](CODE_SIGNING.md).

## License

Hermium is released under the [MIT License](LICENSE).

Hermium runs FFmpeg as a separate program and does not include its code.
FFmpeg is licensed under the LGPL/GPL; see [ffmpeg.org/legal.html](https://ffmpeg.org/legal.html).
The installer bundles an LGPL build of FFmpeg, with its licence and a link to its source
code (see [docs/installer.md](docs/installer.md)).
