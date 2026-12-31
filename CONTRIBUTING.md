# Contributing to Hermium

Thanks for wanting to help! Hermium is a beginner-friendly project, so questions are always welcome.

## Ways to help

- **Report a bug or suggest an idea:** open an [issue](https://github.com/Novoah/Hermium/issues/new/choose).
- **Add a game to the detection list:** add a line to [games.json](games.json) with the game's name and its
  program name (start the game, then look in Task Manager on the Details tab). Use the game itself, not its
  launcher. If the program keeps running after you close the game, add `"needs_window": true`, like Roblox has.
  Run `cargo test` to check the file, and open a pull request.
- **Write code:** pick an issue, say in a comment that you're on it, and open a pull request.

## Setting up

1. Install [Rust](https://rustup.rs). On Windows this also needs the Microsoft C++ Build Tools,
   which the Rust installer offers to set up.
2. Install FFmpeg 8.1 or newer, for example with `winget install Gyan.FFmpeg`.
3. Install [Git](https://git-scm.com), for example with `winget install Git.Git`.
4. Open a new terminal, so it can find what you just installed. Then clone the repository and run it:

   ```
   git clone https://github.com/Novoah/Hermium.git
   cd Hermium
   cargo run
   ```

## Making a change

New to Git? Follow the [Git guide for beginners](docs/git-guide.md), which explains every step.

1. For anything bigger than a tiny fix, open an issue first so we can agree on the idea.
2. Create a branch from `main` with a short, descriptive name, for example `feat/replay-buffer`
   or `fix/settings-typo`. Never commit straight to `main`.
3. Make your change in small commits. Write commit messages in the imperative mood,
   for example "Add hotkey to save a clip".
4. Before you push, run exactly the checks CI runs. All five must pass:

   ```
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo build --workspace --locked
   cargo test --workspace --locked
   cargo about generate --locked installer/third-party-licenses.hbs --output-file target/THIRD-PARTY-LICENSES.txt
   ```

   If the first one fails, run `cargo fmt --all` to fix the formatting for you. The last one needs
   cargo-about once: `cargo install cargo-about --version 0.9.3 --locked --features cli`. It fails
   if a package has a licence that isn't accepted in [about.toml](about.toml). Then we agree on
   that licence in an issue first.

5. If users will notice the change, add a line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased".
6. Push your branch and open one small pull request per change. Fill in the template, and wait for CI to pass
   and a maintainer to review.

## Design rules

These keep Hermium light and safe:

- **No injection into game processes.** Capture only through Windows Graphics Capture, so
  anti-cheat software has nothing to complain about.
- **Keep frames on the GPU** and store only encoded video.
- **Saving a clip must be instant:** join recorded pieces, never re-encode.
- **Low memory:** Hermium and everything it starts, like FFmpeg, must stay under 150 MB of RAM
  together, at every moment. There is one known exception: Trim may use more while it shows or plays
  a 1440p or 4K clip during a recording. The numbers are in [docs/ram.md](docs/ram.md). If you change
  recording, saving, shrinking or a window, run `.\scripts\check-ram.ps1`. It records, saves a
  clip, shrinks one and opens the settings window, and fails if the total goes over the limit even
  for a moment. Add `-Processor` to test the processor instead of the NVIDIA card.
  If Windows says that running scripts is disabled, use
  `powershell -ExecutionPolicy Bypass -File .\scripts\check-ram.ps1`.
- **No accounts, social features or uploads.**
- **Keep it simple:** build what is needed now, not what might be needed later.

## Code rules

- Handle errors with typed error enums (`thiserror`). No `.unwrap()` or `.expect()` outside tests.
- Pin new dependencies to an exact version, for example `serde = "=1.0.230"`, and commit `Cargo.lock`.

## Code of conduct

By taking part you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).
