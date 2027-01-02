# Hermium roadmap

This is the build checklist for Hermium. Everything here runs on your own PC.
There are no accounts, uploads, cloud sync, ads or watermarks, and there never will be.

Phases are ordered so each one builds on the last. Inside a phase, items go from
easiest to hardest. **Version 1** is phases 1 to 6: a clipper anyone can install,
with NVIDIA hardware encoding (every other PC gets a slower fallback), game and mic
sound, automatic game detection, and trimming and sharing-size export. Auto clipping
is last because it is the hardest.

Memory rule: the 150 MB limit applies while recording. Windows you open for a short
time, such as the library or the editor, may use more while they are open, but they
give the memory back when you close them.

Want to help? Pick an unchecked item, open an issue to say you're on it, and see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Done

- [x] Instant replay: save the last N seconds with a hotkey, with no re-encoding
- [x] Choose the clip length and the hotkey
- [x] Video format: H.264, H.265 or AV1
- [x] Choose the capture folder (the `output_folder` setting, or **Choose...** in the settings window)
- [x] Low memory: about 55 MB in total while recording at 1080p, 70 MB at 1440p and 110 MB in 4K (hard limit 150 MB)
- [x] Recording stops whenever Hermium stops; a second copy of Hermium can't break the first

## Version 1

Version 1 is done when:

- every item in phases 1 to 6 is ticked
- the installer works on a clean Windows
- memory stays under 150 MB in a real recording with the settings window open
- the README lists only what has been tested

### Phase 1: Video quality and capture settings (easy)

- [x] Show or hide the mouse cursor in recordings
- [x] Constant or variable frame rate
- [x] Quality presets (Low, Standard, High) plus custom resolution, fps and bitrate
- [x] Aspect ratio: match the screen, or force one (16:9 or 4:3), or stretch 4:3 to 16:9
- [x] Choose which monitor to record, by name and size in the settings window

### Phase 2: Fallback for PCs without a supported encoder (medium)

- [x] CPU encoding as a fallback: H.264 only, using the encoder that comes with Windows, limited to 720p60 or 1080p30. If H.265 or AV1 is chosen, Hermium switches to H.264 and says so. Windows N editions need Microsoft's Media Feature Pack for this.

### Phase 3: App feel (medium)

- [x] Tray icon: runs quietly in the background
- [x] The tray icon says what is recorded and how much is ready
- [x] Settings window (instead of editing settings.json by hand)
- [x] Use new settings right away, without a restart
- [x] **My clips...**: a simple window with your clips to play, trim, shrink, rename or delete (to the Recycle Bin). The full library with thumbnails stays in phase 10.
- [x] Folder picker in the settings window
- [x] Start with Windows, as a clear on/off switch
- [x] Small "clip saved" and "recording started" popups (no game overlay)
- [x] Installer, with a normal uninstall
- [x] Reset settings, and a log file for bug reports

### Phase 4: Trim and share (medium)

- [x] Open a clip right after saving it (**Open last clip** in the tray menu)
- [x] Trim the start and end of a clip
- [x] Compress to fit an upload limit (for example 20 MB for Discord)

### Phase 5: Basic sound (medium)

- [x] Record the sound of the PC (the game and everything else you hear)
- [x] Record the microphone on its own track
- [x] Choose the microphone

### Phase 6: Game detection (medium)

- [x] Game list as a plain JSON file that anyone can add to
- [x] Detect when a listed game starts and stops, and start or stop the buffer
- [x] Add a game by hand (under **Games** in the settings window, or the `extra_games` setting)
- [x] Ask "Record this game?" after you played a game that isn't in the list

## After version 1

### Phase 2b: AMD and Intel graphics cards (medium)

Waits until someone with a real Radeon or Arc card can test it. Until then these PCs
use the fallback from Phase 2. Have one of these cards? Please open an issue.

- [ ] AMD (AMF) and Intel (QuickSync) hardware encoding
- [ ] Choose which graphics card to use

### Phase 7: Hotkeys and feedback (easy to medium)

- [x] Optional sound when a clip is saved, with a volume of its own
- [x] Screenshot hotkey, with an on/off switch
- [x] Extra clip hotkeys, each with its own length (1 second to 1 hour)
- [x] Tap or hold: one key does two lengths
- [x] Mouse side buttons as hotkeys
- [ ] Controller buttons as hotkeys
- [x] Clip names with the game, date and time
- [x] Your own file name template

### Phase 8: More sound options (medium)

- [x] Turn the microphone off and on with a hotkey
- [x] Mic test
- [x] Mono-to-stereo fix for mono microphones
- [ ] Push-to-talk for the microphone
- [ ] Separate track for one chosen app (for example a voice chat app)
- [x] Leave the Discord app out of clips (Windows 11 only)
- [x] Record only the game's sound (Windows 11 only): follows the game and its helper programs, and shows a message if nothing is heard
- [ ] Per-app capture list with a volume for each source
- [ ] Noise suppression with a strength setting

### Phase 9: Recording modes (medium)

- [x] Record the whole session of a game by itself, next to instant replay
- [x] Turn recording off for a while without quitting Hermium
- [x] Desktop mode: record a monitor when no game is running, then switch to the game when one starts
- [x] Switch to a game automatically after it has had focus for 20 seconds
- [x] Switch hotkey for games
- [x] Long recording start/stop hotkey
- [x] Bookmark hotkey during long recordings
- [x] Per-game settings (quality, clip length)

### Phase 10: Clip library and storage (medium)

- [ ] Full library with thumbnails, built on **My clips...** from version 1
- [x] Screenshots in **My clips...**
- [x] Search and a game filter in **My clips...**
- [x] Game name saved in each clip (its title is the name of the file)
- [x] Favorites (the storage limit never deletes them)
- [x] Undo for deleting a clip (instead of a trash folder of our own, clips go to the Recycle Bin)
- [x] Storage limit that deletes the oldest clips (renamed clips always stay)
- [ ] Import existing videos

### Phase 11: Editor extras (medium to hard)

- [x] Timeline with bookmark markers
- [x] Undo, redo and zoom in the trim window
- [x] Save the picture you see as a screenshot
- [x] Split a clip and remove a part
- [x] Mute single audio tracks
- [ ] Crop for vertical video
- [ ] Slow motion

### Phase 12: Keyboard and mouse display (medium)

- [ ] Keyboard and mouse input display, drawn onto the clip when you export it (off by default)
- [ ] Shows and logs only the keys in the on-screen layout plus the mouse buttons, only while a game is the active window. Typed text is never recorded, and the log stays in memory until a clip is saved.

### Phase 13: Auto clipping (hardest, last)

- [ ] Master on/off switch and a custom length for auto clips
- [ ] Save kills, deaths and other events, using only official data that a game offers (never reading game memory, so anti-cheat stays happy). Starts with Rocket League, Dota 2, Counter-Strike 2 and League of Legends.
- [ ] Game setup: some games need a small config file in the game folder. Hermium asks first, or shows the steps, and never changes game files quietly.
- [ ] Name a clip after the latest game event
- [ ] Steam achievement clips, filtered by rarity
- [ ] Voice clipping with your own trigger phrases and a clip length for each phrase (off by default; the speech part only loads when you turn it on)
- [ ] Bookmarks instead of clips while a long recording runs
- [ ] Optional end-of-match recap

## Not planned

- **Buffer in memory instead of on disk.** A 30-second 1440p buffer is about 95 MB on its
  own, which would push Hermium past its 150 MB memory limit. The buffer stays on disk.
- **Text, music and sound effects in the editor.** Built-in music and effects would need
  a library we have the rights to ship, and Hermium is a clipper, not a video editor.
- **Webcam overlay and virtual camera.** Not wanted. Hermium stays a small clipper.
- **Auto clipping for games without official data, such as VALORANT and Overwatch 2.**
  These wait until those games offer something official.
