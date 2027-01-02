# Changelog

All notable changes to Hermium are listed here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and Hermium uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Leave your friends in Discord out of your clips: choose **Everything except Discord** in the settings, under Sound.
  The game and your music stay. It works for the Discord app on Windows 11, not for Discord in a browser.
- Record only the game's sound, without your music and voice chat: choose **Only the game** in the settings, under Sound.
- Hermium tells you once if Medal or OBS is open too. Two recorders need more memory, and a hotkey works in only one
  of them.
- A clip that is small enough for Discord has **Copy for Discord** in **My clips...**. Click it, and paste the clip in
  a chat with Ctrl+V. **Show in folder**, behind the three dots, opens the folder with the clip selected.
- Buttons of an Xbox, PS5 or PS4 controller can be hotkeys, one or more together, like `PadView+PadRB`. Nobody has
  tested this with a real Xbox or PS4 controller yet. If you have one, please tell us whether it works.
- Copy your last clip for Discord with a hotkey, the new `copy_hotkey` setting. If the clip is too big, Hermium
  shrinks it first. Then press Ctrl+V in a chat.
- **Screenshots** at the top of **My clips...** shows your screenshots, and the pictures you saved in the trim window. You
  can open, copy, rename and delete them there.
- Deleted the wrong clip in **My clips...**? Click **Undo** at the bottom, and it comes back from the Recycle Bin.
- Reporting a bug is easier: **Copy for a report** in the settings, under App, copies your versions of Windows, Hermium
  and FFmpeg, your graphics card and your screens. Hermium sends nothing by itself.
- Favorites in **My clips...**: click the star on a clip. **Favorites** at the top shows only those, and the storage limit
  never deletes them.
- Do you play in a stretched resolution, like 1280 x 960? Choose **Stretched to 16:9** under **Shape** in the settings,
  and your clips look like your game does. Before, they were 4:3.
- **My clips...** looks calmer. The play button and the empty star are only there when the mouse or the keyboard is on a
  clip, and a favorite has a green star. The buttons have icons, and no box until the mouse is on them.
- Turn your microphone off and on with a hotkey, the new `microphone_hotkey` setting. While it is off, Hermium closes
  the microphone and your clips have no voice. In Discord and in the game, your friends still hear you.
- Choose how loud the ding is, in the settings under App. You hear it when you change it. The `ding_volume` setting goes
  from 0 to 200%, and it is also for the sound when something goes wrong.
- Hermium can tell you when there is a new version: once with a popup, and with a line in the tray menu that opens the
  download page. Turn on **Tell me about new versions** in the settings, under App. It then looks on GitHub once a day.
- Hermium asks about games it doesn't know. After a program filled your screen for 3 minutes and you left it, a popup
  asks if you want to record it. Click it, and choose **Yes**, **No** or **Never ask again**. It asks once for each
  program, and never while you play.
- Test your microphone in the settings, under **Sound**: click **Test**, and you hear yourself live while you talk, as
  loud as in your clips. A bar shows what Hermium hears. You can change the volume while you listen. Nothing is saved.
- The trim window shows the bookmarks of a long recording on the timeline. Click one to go there, or press **B** for the
  next one.

### Changed

- **My clips...** shows your clips as cards, grouped by day, with a bigger picture and the length of every clip. Click the
  picture to play a clip. **Rename** and **Delete** are behind the three dots.
- A clip in **My clips...** shows on its own card how far shrinking is. At the bottom, you see how much room your clips
  take, also as a bar if you have a storage limit, and there is a button for the folder.
- The settings window has a page for each kind of setting, with a list of them on the left. You choose a look from
  small pictures of its colors, **Undo changes** goes back to what you saved last, and the Tab key scrolls along.
- The settings window is calmer: there are no lines around and inside the boxes anymore. Only what you can type in has
  a border, and the choice you made.
- Every setting is in the settings window now, also the names of your clips, recording your screen without a game, a
  length and quality of its own for a game, and the hotkeys for pausing, bookmarks and long recordings. The new
  **Hotkeys** page tells you if two hotkeys are the same, and a button turns a hotkey off.
- **Trim** plays your clip, with sound. A timeline shows how loud the clip is, so you find the right moment sooner. Drag
  its green handles, type the times, or click **Start here** and **End here** to cut at the picture you see. It also says
  about how big the new clip gets.
- **Trim** can take back changes and make them again, also with Ctrl+Z and Ctrl+Y. Zoom in with the buttons or the **+**
  and **-** keys, so a short moment is easy to hit. The **0** key shows the whole clip again.
- **Save picture** in **Trim** saves the picture you see next to the clip, as a PNG file as big as the video.
- **Trim** can take a part out of the middle of a clip. Click **Split** at its start and at its end, and then **Remove
  part**. The new clip still has the full quality. It can only go on at certain pictures, about every 2 seconds, so the
  end of the part moves to the nearest one. **Put part back** brings the part back.
- Every quality in the settings says how much space a 30-second clip and an hour take.
- New clips from an NVIDIA card need less memory to play, most of all in 4K.
- The popups are smaller and have an icon of their own for each kind: a clip, a screenshot, a bookmark, a long
  recording, a pause, shrinking, ready to share, a new version, and a warning when something went wrong.
- Saving a clip needs less memory. In 4K, Hermium went up to 185 MB for a moment, and now it stays under 120 MB.

### Fixed

- If your settings have a game that Hermium doesn't know, for example because of a typo, pausing doesn't show that
  warning again anymore. It was there instead of the popup that says Hermium is paused.
- The pictures in **My clips...** are sharp if Windows shows everything bigger, like at 150% on many laptops.

## [0.1.0-beta.6] - 2026-12-31

The sixth test version. Hermium can record a whole match or every game from start to end, and you can pause it and set
bookmarks. It works on laptops with two graphics chips, knows many more games, and has a new look.

### Added

- Choose what new clips are called with the `clip_name` setting, for example `{date} {time} in {game}`. For now, you
  can only change it in `settings.json`.
- If two games are open, Hermium switches to the one that has been in front for 20 seconds. Before, it kept recording
  the first one until you closed it. The new `switch_hotkey` setting does it right away.
- Give a game its own clip length and quality with the `per_game` setting. This one is only in `settings.json` for
  now, too.
- The new `desktop_mode` setting records your screen while no game is running, and the game once one starts. For
  now, it is only in `settings.json`.
- Hermium remembers which clips it saved. So the storage limit never deletes a video from another program, whatever
  your clips are called.
- The side buttons of your mouse can be hotkeys: `Mouse4` and `Mouse5`, also with Ctrl, Alt, Shift or Win.
- If your microphone only fills the left or the right side, you hear your voice in both ears now. Hermium notices
  that by itself.
- Start and stop a long recording with a hotkey, for example for a whole match. Choose the key with the
  `record_hotkey` setting. You can still save clips in between.
- Hermium can record every game from its start until it closes. Turn it on with the `record_session` setting.
- Clips and long recordings have the name of the game in the file, so it isn't lost when you rename or move them.
  Windows shows it as the album in the properties of the video.
- Pause the recording with a hotkey, the new `pause_hotkey` setting. Press it again to go on.
- Mark a moment during a long recording with a hotkey, the new `bookmark_hotkey` setting. In the video, every bookmark
  is a chapter.
- Hermium knows 8 more games: Aimlabs, Bloons TD 6, Chained Together, FINAL FANTASY VII REMAKE INTERGRADE, LEGO
  Batman: Legacy of the Dark Knight, Madrun, PEAK and Stick Fight: The Game.
- Hermium knows Roblox. It stops when you close the window, even though Roblox keeps running in the background.
- Hermium knows 122 more popular games. Their program names come from public lists, and we haven't tested them all. If
  Hermium doesn't notice one of them, please tell us.

### Changed

- Hermium starts in space gray with green now. It takes the place of the black look. If you already use Hermium, your
  windows keep the colors they have, and you can choose space gray under **Look** in the settings.
- The settings window is easier to read: every setting has a line that says what it does, and things you turn on or
  off have a switch. Buttons and texts are a little bigger in all windows.
- The text in all windows is easier to read. It has the letters of Windows now, like the popups.

### Fixed

- On a PC with an NVIDIA card and a second graphics chip, like many laptops, recording and shrinking work if Windows
  picks the other chip. Before, the recording kept stopping.

## [0.1.0-beta.5] - 2026-12-25

The fifth test version. Clips are smoother on fast screens, and have the right length after moments without movement.
Hermium's windows have a new look, it warns you if your game is on another screen, and it goes on by itself when
another program has one of its files open.

### Added

- The installer includes `THIRD-PARTY-LICENSES.txt` and `Rust-LICENSES.html`, with the licences of the code and fonts inside Hermium.
- Hermium's windows and popups have their own colors: ink blue, with wing green for the main button. They are always
  dark, also if Windows is in light mode. **Look** in the settings has three other looks to choose from.
- If the game is on another screen than the one Hermium records, Hermium says so once, for example "VALORANT is
  on screen 2, but Hermium records the main screen". It only warns: your settings and the recording stay as they are.
- The settings window tells you if a hotkey is just a letter or a number, like `S`. You can't type that key in other
  programs while Hermium runs.

### Fixed

- **My clips...** uses new settings right away. Before, it kept the old clips folder and upload size
  until you closed it.
- If you save the settings while Hermium is still starting, it uses them. Before, it could miss them.
- Shrinking the same clip from the tray menu and from **My clips...** at the same time no longer
  writes to the same file twice. The second one says that the clip is already being shrunk.
- You can't give a clip the name that the small version of another clip gets, like `ace-small` if there is an `ace`.
  Before, shrinking `ace` replaced that clip.
- If no screen is on, for example because Hermium starts with Windows before you switch it on, Hermium waits for it.
  Before, it gave up after a few seconds. Recording also starts sooner after your screen comes back.
- If another program has a piece of the last recording open, for example a video player or a backup, Hermium waits
  and then starts recording by itself. Before, it stopped recording until you started Hermium again.
- If the driver of your graphics card hangs when Hermium starts, Hermium records with the processor after a while.
  Before, it recorded nothing and didn't say so.
- If the sound can't start after the recording stopped by itself, Hermium really starts again. Before, the first
  try left FFmpeg running, and Hermium didn't record until you started it again.
- If the disk is full, taking a screenshot and **Shrink for Discord** say so too. A failed screenshot no longer
  leaves a broken picture behind.
- Clips are smoother: on some screens, a 60 fps clip of a fast game only had about 55 different pictures a second, and
  the others were copies. Now it has 60. This needs an NVIDIA card and a constant frame rate.
- Screenshots work if the name of your clips folder has `%d` in it, like `50%done`.
- **Open clips folder** opens the right folder if you wrote it with `/`, like `D:/Clips`, or if it has a comma in its
  name. If the folder isn't there, Hermium makes it again or says why it can't. Before, all of these opened Documents.
- In a clip saved a few seconds after the recording started, the sound is no longer a bit early.
- After a long moment in which nothing moves on the screen, a clip is no longer much longer than you asked for,
  or too short. With a variable frame rate, its sound no longer slips away from the picture either.
- If you save a clip after a minute or two without any movement on the screen, it has the new pictures too. It can take
  a while then, because Hermium waits until they are there. If nothing moved for more than 2 minutes and you save just
  when something moves again, that one clip can miss the first second or so of the movement.
- On a busy PC, the picture of a clip no longer ends a bit too early.
- If you trim a clip, shrink it and keep only the small version, trimming and shrinking the same clip again no longer
  replaces that small version.
- If another program had one of your hotkeys when Hermium started, close that program and press **Save** in the
  settings to use the hotkey. Before, you had to start Hermium again.
- While a long clip is being trimmed, **Open last clip** and **Shrink last clip for Discord** no longer take the
  unfinished one.
- In **My clips...**, you can't give a clip the name of a deleted clip whose small version is still there. Shrinking the
  renamed clip would have replaced that small version.
- On a small screen, like many laptops, the **Save** button of the settings window is no longer behind the taskbar.
- If your clips folder is a whole drive like `E:\` or a network folder, and it isn't there, Hermium says so. Before,
  you only got a code when saving a clip.
- Every clip and screenshot left something small open in Windows until Hermium was closed. Now nothing is left.
- A clip you named `clip-1` or `clip-2` yourself is never deleted by the storage limit. Before, Hermium thought that
  it had made up that name.
- If Windows doesn't let Hermium write to the clips folder, the message says so. Before, it only gave a code.
- If another program has `settings.json` open just when it changes, Hermium uses the new settings as soon as it can
  read them. Before, it skipped them.
- If a cleaning program deletes pieces of the recording, Hermium still saves the newest seconds that are left. Before,
  it couldn't save anything for a while.
- If another program has the old log open, Hermium keeps writing in its log.
- If Hermium or the PC stops while a clip is being saved, no clip that doesn't play stays behind.
- After a long time without movement on the screen, clips have the right picture again within a few seconds.
  Before, that could take several minutes.
- Half-made clips that a crash or a power cut left in the clips folder are deleted when Hermium starts.
  They weren't in **My clips...**, but took up room.

## [0.1.0-beta.4] - 2026-12-24

The fourth test version. It starts on a clean Windows, which beta 3 didn't. Also new: a clip hotkey you can tap or
hold, the recording starts again by itself after a crash or a switched-off screen, and clear messages when the disk is
full.

### Added

- One clip hotkey can save two lengths: tap it for the normal length, or hold it for half a second for a longer
  clip. Off until you choose **Length when held** in the settings window, or `hold_seconds`.
- Point at the tray icon to see what is recorded and how much is ready, for example "42 of 60 seconds ready". The
  tray menu shows it at the top too.
- **Shrink for Discord** in **My clips...** shows how far it is, and you can cancel it. If you cancel, or if it
  fails, an older small version of the clip stays.

### Changed

- If the recording stops by itself, for example because FFmpeg crashed, Hermium starts it again and says so. Before,
  it quit. If it stops four times in a row, each time within a minute, Hermium tries again every 30 seconds, for
  example until your screen is back on. It only shows an error and quits if the recording never worked.
  Closing the game starts the count over.
  The graphics card gets a few seconds to come back, before the processor takes over with a smaller video.
- If the clips folder can't be used, for example because its drive isn't plugged in, Hermium keeps running and says
  so. Before, it quit at the start.
- If nothing is recorded yet, the message now gives both possible reasons: Hermium has just started, or nothing has
  moved on the screen yet. Windows sends no new pictures while the screen stands still.
- The settings window only accepts a full path for the clips folder, and takes the quotes off a path you pasted.
  Before, it said "Saved", but clips could end up in the wrong place or could not be saved. A path that isn't full in
  `settings.json` is caught too.

### Fixed

- If the disk is full, Hermium says so when a clip can't be saved, and no longer leaves a broken clip behind. It also
  says so when the recording stops because of it, and when a trimmed clip can't be saved.
- Without an NVIDIA card, the sound was a bit late on some PCs.
- If Windows is too busy to show the tray icon, for example right after you sign in, Hermium keeps trying. Before, the
  icon stayed away until you started Hermium again.
- Hermium starts on a clean Windows. Before, it only started if another program had already installed
  Microsoft's `VCRUNTIME140.dll`.
- Your own games are also found if you leave out `.exe`, or paste the full path of the game.
- If `settings.json` is damaged, Hermium opens the settings window so you can repair it. Before, it quit. A power cut
  while saving the settings no longer damages the file.
- If a window of Hermium is already open, choosing it in the tray menu brings it to the front. Before, nothing happened.
- Screenshots work again if the clips folder was deleted while Hermium runs, or its drive was plugged in later.
- In a clip saved right after the recording started, the sound could be a bit early.
- If you close a game while another one is already open, clips of the second game get its own name and folder.

## [0.1.0-beta.3] - 2026-12-22

The third test version: clips in your screen's shape, a screen picker, extra clip hotkeys, clip names with
the game and the time, search in **My clips...** and muting a sound when trimming.

### Added

- Extra clip hotkeys, each with its own length, for example Alt+F6 for the last 15 seconds: **Add a clip hotkey**
  in the settings window, or `extra_hotkeys`.
- Turn off the ding that plays in fullscreen games when a clip or screenshot is saved: a checkbox in the settings
  window, or `clip_sound`.
- Choose a connected screen by name and resolution in Settings.
- Record your microphone, on its own track. It is off until you choose one, in the settings window or with
  `microphone`. The first track has everything together, because Discord and most players only play that one.
  Make your voice louder or softer with the slider in the settings window, or with `microphone_volume`.
  You can also choose the microphone that Windows uses for calls, which can be a different one.
- Storage limit (`storage_limit_gb`, off by default): when you save a clip and all clips together are over
  it, the oldest ones are deleted for good. Clips you renamed don't count and always stay.
- Log file for bug reports: `%LOCALAPPDATA%\Hermium\hermium.log` says what Hermium did and what went wrong.
  It stays on your PC, and your Windows user folder is left out. **Open log folder** in the settings window
  shows it.
- **Reset settings** button in the settings window.
- Find a clip in **My clips...**: a search box for its name or game, and a list to show one game only.
- **Open last clip** in the tray menu plays the newest clip in your normal video player.
- `scripts/measure-ram.ps1` measures how much RAM Hermium, or another clipping app like Medal, uses while
  you play. [docs/ram.md](docs/ram.md) has the results: in Valorant Hermium used 53 MB at 1080p, Medal 959 MB.
- Leave a sound out when you trim: a checkbox for each sound in the clip, like **PC sound** and **Microphone**,
  for example to share a clip without your voice.
- Hermium works without an NVIDIA graphics card. Your processor then makes the video, in H.264 and at most
  720p at 60 fps or 1080p at 30 fps. The popup at the start of a recording says so. Shrinking clips works
  too. An NVIDIA card that can't make the chosen `codec` now records in H.264 instead of stopping.
- Choose the shape of clips with `aspect_ratio`, or **Shape** in the settings window: `16:9` or `4:3` cut the
  same amount off both sides of the screen.

### Changed

- The installer and the uninstaller ask you to close Hermium first if it is running.
- Clips and screenshots are named with the game and the time on your clock, like
  `VALORANT 2026-12-22 14-20-55.mp4`, `Clip 2026-12-22 14-20-55.mp4` without a game, and
  `Screenshot 2026-12-22 14-20-55.png`. Before, they were named with a number, like `clip-1797945749.mp4`.
  The storage limit still deletes only clips with a name from Hermium, old or new.

### Fixed

- Clips are no longer stretched when a game changes the screen's resolution or shape. Once the new size has stayed
  for about 10 seconds, Hermium starts recording again with it, so a clip saved right after that is shorter.
  A short alt-tab, or a game that takes a few seconds to close, doesn't start it again.
- Without an NVIDIA card, the "recording started" popup says the size the clips really have, like 1480 x 620 on
  an ultrawide screen. Before, it always said 720p or 1080p.
- Windows' own player always plays the track with everything together. Before, it sometimes picked only the PC
  sound, so you didn't hear the microphone in it.
- Clips have the shape of your screen. Before, a screen that isn't 16:9, like an ultrawide one, gave clips
  with a black bar at the bottom or the right.
- Hermium keeps running when another program already uses its clip hotkey, like Alt+F9 with NVIDIA's overlay.
  It warns, and Save clip in the tray menu still works. Before, it stopped and was gone from the tray. Starting
  Hermium a second time still says it is already running.
- A warning, like a hotkey that another program already uses, can still be read when a recording starts right
  after it. Before, the "Recording" popup replaced it at once.
- H.264 clips are at most 4096 pixels wide, with the same shape, because NVIDIA can't make wider ones. Before,
  a very wide screen, like a 5120 x 1440 one, could not record in H.264 at its own size.
- Quitting Hermium also closes its windows, like **My clips...**. Before, they stayed open, and uninstalling
  then left `hermium.exe` behind.
- Starting a recording or shrinking a clip no longer goes over the memory limit for a moment.
- Clips have the right color label. Before, some players and video editors could show them with wrong colors.

## [0.1.0-beta.2] - 2026-12-20

The second test version: sound, a clip list, trimming and a folder per game.

### Added

- Clips have sound: everything you hear on your PC. Turn it off with `game_sound`.
- **Choose...** button in the settings window to pick the folder for your clips.
- In a game in exclusive fullscreen you hear an error sound if a clip or screenshot could not be saved.
- **Trim last clip...** in the tray menu cuts the start and end off the newest clip. The part you keep
  is copied without re-encoding, into a new file next to the original.
- **My clips...** in the tray menu shows all your clips with a picture. Play, trim, shrink, rename or
  delete them there. Deleted clips go to the Recycle Bin.

### Changed

- Every game has its own folder for its clips, like `Videos\Hermium\VALORANT`. Older clips stay where
  they are.
- The settings window gives memory back to Windows as soon as it is open.
- Shrinking a clip needs less memory, above all for trimmed clips.

### Fixed

- `monitor: 0` now always records your main screen. Before, it was the first screen Windows listed,
  which on some PCs with two screens is the other one. If you changed `monitor` to 1 to work around
  this in beta 1, change it back to 0.

## [0.1.0-beta.1] - 2026-12-20

The first test version, for beta testers.

### Added

- Windows installer (`installer\build.ps1`, Inno Setup): installs for the current user without
  admin rights, bundles an LGPL build of FFmpeg, and never deletes clips when uninstalled.
- Hermium logo: shown in the README and built into `hermium.exe` as its icon.
- Instant replay: Hermium records nonstop and saves the last `clip_seconds` when you press
  the hotkey (default Alt+F8). Saving joins recorded pieces without re-encoding, in well under a second.
- Game detection: Hermium records only while a game from `games.json` is running. Add your own with
  `extra_games`, or set `game_detection` to `false` to record all the time. After a game closes, the
  hotkey still saves its last seconds until the next game starts.
- Tray icon next to the clock, with a menu to save a clip, open the clips folder, open the settings or quit.
- Small popups when a game starts recording, a clip or screenshot is saved, or something goes wrong.
  Hermium draws them itself, so a new one replaces the old one at once, and they are left out of recordings.
  In a game in exclusive fullscreen you hear a ding instead, because a popup would minimize the game.
  Turn them off with `show_popups`.
- Settings window with everything from `settings.json`, opened from the tray icon. New settings are used
  within a few seconds, without a restart.
- **Shrink last clip for Discord** in the tray menu makes a small version of the newest clip next to it.
  A popup with a ding tells you when it is ready and where it is.
  The size is set with `upload_limit_mb` (20 MB, Discord's free limit).
- Hermium runs without a terminal window, and FFmpeg no longer opens one either. If Hermium can't start
  or has to stop, a message box says why.
- `hotkey` setting.
- Screenshot hotkey (`screenshot_hotkey`, default Alt+F7) that saves a PNG of the screen.
- `codec` setting to record in H.264, H.265 or AV1.
- Quality presets (`quality_preset`: low, standard, high, custom) with `resolution` and `bitrate_mbps` for custom.
- `show_cursor` setting to hide the mouse pointer, and `frame_rate_mode` for constant or variable frame rate.
- `start_with_windows` setting (off by default) that starts Hermium when you sign in to Windows.
- FFmpeg now stops automatically whenever Hermium stops.
- `scripts/check-ram.ps1` checks that Hermium stays under 150 MB of RAM (it uses about 50 MB).

- Record the screen to an MP4 file with Windows Graphics Capture and NVIDIA NVENC (through FFmpeg).
- `settings.json` in `%APPDATA%\Hermium` to choose clip length, fps, quality and monitor.
- Steady (constant) frame rate in recordings.
- Unit tests, GitHub Actions CI, issue and pull request templates, and Dependabot.

### Changed

- Hermium no longer records a single fixed-length video; it runs the replay buffer instead.
- The `quality` setting is replaced by quality presets and a bitrate. The default is now 1080p, 60 fps, 12 Mbps.

- Rewrote the project in Rust (it started as a C# "hello world").
- Pinned dependencies and the Rust toolchain to exact versions.
- Errors are now typed (`thiserror`) instead of plain text.

### Fixed

- Hermium no longer says "could not find FFmpeg" when FFmpeg is installed but fails to start
  (for example, access denied). It now shows the real reason.
