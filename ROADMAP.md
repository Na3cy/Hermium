# Hermium roadmap

This is the build checklist for Hermium. Everything here runs on your own PC.
There are no accounts, uploads, cloud sync, ads or watermarks, and there never will be.

Phases are ordered so each one builds on the last. Inside a phase, items go from
easiest to hardest. **Version 1** is phases 1 to 4. Auto clipping is last because it is the hardest.

Want to help? Pick an unchecked item, open an issue to say you're on it, and see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Done

- [x] Instant replay: save the last N seconds with a hotkey, with no re-encoding
- [x] Choose the clip length and the hotkey
- [x] Low memory: about 50 MB in total while recording (hard limit 150 MB)
- [x] Recording stops whenever Hermium stops; a second copy of Hermium can't break the first
- [ ] Video format: H.264, H.265 or AV1 (in review)

## Phase 1: Video quality and capture settings (easy)

- [ ] Show or hide the mouse cursor in recordings
- [ ] Constant or variable frame rate
- [ ] Quality presets (Low, Standard, High) plus custom resolution, fps and bitrate
- [ ] Aspect ratio: match the game, or force one (for example 16:9)
- [ ] Choose which monitor to record (already a setting; add a friendly picker later)

## Phase 2: Hotkeys and feedback (easy to medium)

- [ ] Optional sound when a clip is saved
- [ ] Screenshot hotkey, with an on/off switch
- [ ] Extra clip hotkeys, each with its own length (15 seconds to 5 minutes, or custom)
- [ ] Tap or hold: one key does two lengths
- [ ] Mouse side buttons and controller buttons as hotkeys
- [ ] File naming template (game, date, time)

## Phase 3: Audio (medium)

- [ ] Record game sound and microphone as separate tracks
- [ ] Choose the microphone, with a mic test
- [ ] Mono-to-stereo fix for mono microphones
- [ ] Push-to-talk for the microphone
- [ ] Separate track for one chosen app (for example a voice chat app)
- [ ] Per-app capture list with a volume for each source
- [ ] Noise suppression with a strength setting

## Phase 4: Games and recording modes (medium)

- [ ] Game list as a plain JSON file that anyone can add to
- [ ] Detect when a listed game starts and stops, and start or stop the buffer
- [ ] Add a game by hand
- [ ] Recording modes: instant replay, record the whole session, or off
- [ ] Desktop mode: record a monitor when no game is running, then switch to the game when one starts
- [ ] Switch to a game automatically after it has had focus for 20 seconds, plus a switch hotkey
- [ ] Long recording start/stop hotkey, and a bookmark hotkey during long recordings
- [ ] Per-game settings (quality, clip length)

## Phase 5: App feel (medium)

- [ ] Tray icon: runs quietly in the background
- [ ] Settings window (instead of editing settings.json by hand)
- [ ] Start with Windows, as a clear on/off switch
- [ ] Small "clip saved" and "recording started" popups (no game overlay)
- [ ] Reset settings, and a logging mode for bug reports

## Phase 6: More encoders (medium)

- [ ] AMD (AMF) and Intel (QuickSync) hardware encoding
- [ ] Choose which graphics card to use
- [ ] CPU encoding as a fallback
- [ ] Buffer in memory instead of on disk, as an option

## Phase 7: Clip library and storage (medium)

- [ ] Choose the capture folder
- [ ] Library window: clips and screenshots with thumbnails, filter by game, search
- [ ] Clip title and game name saved with each clip
- [ ] Favorites and a trash folder
- [ ] Storage limit with auto-delete of the oldest files (optionally only long recordings)
- [ ] Import existing videos

## Phase 8: Editor (medium to hard)

- [ ] Open a clip right after saving it
- [ ] Trim on a timeline, with bookmark markers
- [ ] Compress to fit an upload limit (for example 10 MB)
- [ ] Mute single audio tracks
- [ ] Crop for vertical video
- [ ] Slow motion, text, music and sound effects

## Phase 9: Overlays (hard)

- [ ] Webcam in a corner of the video
- [ ] Virtual camera support
- [ ] Keyboard and mouse input display
- [ ] Optional end-of-match recap

## Phase 10: Auto clipping (hardest, last)

- [ ] Master on/off switch and a custom length for auto clips
- [ ] Save kills, deaths and other events, using only official data that a game offers (never reading game memory, so anti-cheat stays happy)
- [ ] Steam achievement clips, filtered by rarity
- [ ] Voice clipping with your own trigger phrases
- [ ] Bookmarks instead of clips while a long recording runs
