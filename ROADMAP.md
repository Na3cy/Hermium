# Hermium roadmap

This is the build checklist for Hermium. Everything here runs on your own PC.
There are no accounts, uploads, cloud sync, ads or watermarks, and there never will be.

Phases are ordered so each one builds on the last. Inside a phase, items go from
easiest to hardest. **Version 1** is phases 1 to 6: a clipper anyone can install,
on any graphics card, with game and mic sound, automatic game detection, and
trimming and sharing-size export. Auto clipping is last
because it is the hardest.

Want to help? Pick an unchecked item, open an issue to say you're on it, and see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Done

- [x] Instant replay: save the last N seconds with a hotkey, with no re-encoding
- [x] Choose the clip length and the hotkey
- [x] Video format: H.264, H.265 or AV1
- [x] Choose the capture folder (the `output_folder` setting, or **Choose...** in the settings window)
- [x] Low memory: about 65 MB in total while recording (hard limit 150 MB)
- [x] Recording stops whenever Hermium stops; a second copy of Hermium can't break the first

## Version 1

### Phase 1: Video quality and capture settings (easy)

- [ ] Show or hide the mouse cursor in recordings (in review)
- [ ] Constant or variable frame rate (in review)
- [ ] Quality presets (Low, Standard, High) plus custom resolution, fps and bitrate (in review)
- [ ] Aspect ratio: match the game, or force one (for example 16:9)
- [ ] Choose which monitor to record (already a setting; a friendly picker comes with the app window)

### Phase 2: Every graphics card (medium)

- [ ] AMD (AMF) and Intel (QuickSync) hardware encoding
- [ ] Choose which graphics card to use
- [ ] CPU encoding as a fallback

### Phase 3: App feel (medium)

- [ ] Tray icon: runs quietly in the background
- [x] Settings window (instead of editing settings.json by hand)
- [x] Use new settings right away, without a restart
- [x] Folder picker in the settings window
- [ ] Start with Windows, as a clear on/off switch (in review)
- [x] Small "clip saved" and "recording started" popups (no game overlay)
- [ ] Installer, with a normal uninstall (in review)
- [ ] Reset settings, and a logging mode for bug reports

### Phase 4: Trim and share (medium)

- [ ] Open a clip right after saving it
- [x] Trim the start and end of a clip
- [x] Compress to fit an upload limit (for example 20 MB for Discord)

### Phase 5: Basic sound (medium)

- [x] Record the sound of the PC (the game and everything else you hear)
- [ ] Record the microphone on its own track
- [ ] Choose the microphone

### Phase 6: Game detection (medium)

- [x] Game list as a plain JSON file that anyone can add to
- [x] Detect when a listed game starts and stops, and start or stop the buffer
- [x] Add a game by hand (the `extra_games` setting; a button comes with the app window)

## After version 1

### Phase 7: Hotkeys and feedback (easy to medium)

- [ ] Optional sound when a clip is saved
- [ ] Screenshot hotkey, with an on/off switch
- [ ] Extra clip hotkeys, each with its own length (15 seconds to 5 minutes, or custom)
- [ ] Tap or hold: one key does two lengths
- [ ] Mouse side buttons and controller buttons as hotkeys
- [ ] File naming template (game, date, time)

### Phase 8: More sound options (medium)

- [ ] Mic test
- [ ] Mono-to-stereo fix for mono microphones
- [ ] Push-to-talk for the microphone
- [ ] Separate track for one chosen app (for example a voice chat app)
- [ ] Per-app capture list with a volume for each source
- [ ] Noise suppression with a strength setting

### Phase 9: Recording modes (medium)

- [ ] Recording modes: instant replay, record the whole session, or off
- [ ] Desktop mode: record a monitor when no game is running, then switch to the game when one starts
- [ ] Switch to a game automatically after it has had focus for 20 seconds, plus a switch hotkey
- [ ] Long recording start/stop hotkey, and a bookmark hotkey during long recordings
- [ ] Per-game settings (quality, clip length)

### Phase 10: Clip library and storage (medium)

- [x] Window with all clips and their pictures: play, trim, shrink, rename and delete (to the Recycle Bin)
- [ ] Also show screenshots there, filter by game, search
- [ ] Clip title and game name saved with each clip
- [ ] Favorites and a trash folder
- [x] Storage limit that deletes the oldest clips (to the Recycle Bin; renamed clips always stay)
- [ ] Import existing videos

### Phase 11: Editor extras (medium to hard)

- [ ] Timeline with bookmark markers
- [ ] Mute single audio tracks
- [ ] Crop for vertical video
- [ ] Slow motion, text, music and sound effects

### Phase 12: Overlays (hard)

- [ ] Webcam in a corner of the video
- [ ] Virtual camera support
- [ ] Keyboard and mouse input display
- [ ] Optional end-of-match recap

### Phase 13: Auto clipping (hardest, last)

- [ ] Master on/off switch and a custom length for auto clips
- [ ] Save kills, deaths and other events, using only official data that a game offers (never reading game memory, so anti-cheat stays happy)
- [ ] Steam achievement clips, filtered by rarity
- [ ] Voice clipping with your own trigger phrases
- [ ] Bookmarks instead of clips while a long recording runs

## Not planned

- **Buffer in memory instead of on disk.** A 30-second 1440p buffer is about 95 MB on its
  own, which would push Hermium past its 150 MB memory limit. The buffer stays on disk.
