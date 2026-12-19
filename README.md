# Hermium

A free, open-source game clipper for Windows. Hermium keeps an instant replay
buffer running in the background so you can save the last moments of your game
with one hotkey, while using as little memory as possible.

> **Status:** very early. Right now it records your screen and saves it to `Videos\Hermium`.
> Clip length, fps, quality and screen are set in `%APPDATA%\Hermium\settings.json`
> (created with defaults the first time you run it).

## Planned features

- Instant replay: press a hotkey to save the last 30 seconds
- Hardware encoding (NVIDIA NVENC, AMD AMF, Intel QuickSync)
- Game and microphone audio on separate tracks
- Automatic game detection from a simple, community-editable JSON list
- Clip library, trimming and export (including "compress to Discord size")
- No injection into game processes, so it is safe with anti-cheat
- No accounts, no social feed, no uploads

## Running it from source

1. Install [Rust](https://rustup.rs) (on Windows this also needs the Microsoft C++ Build Tools).
2. Install FFmpeg 8.1 or newer, for example with `winget install Gyan.FFmpeg`.
3. In a terminal, from this folder, run:

   ```
   cargo run
   ```

Hermium uses an NVIDIA graphics card (NVENC) for now. AMD and Intel support is planned.

## License

[MIT](LICENSE)
