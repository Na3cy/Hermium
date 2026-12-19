# Contributing to Hermium

Thanks for wanting to help! Hermium is a beginner-friendly project, so questions are always welcome.

## Ways to help

- **Report a bug or suggest an idea:** open an [issue](https://github.com/Na3cy/Hermium/issues/new/choose).
- **Add a game to the detection list** (coming soon): edit the JSON file and open a pull request.
- **Write code:** pick an issue, say in a comment that you're on it, and open a pull request.

## Setting up

1. Install [Rust](https://rustup.rs). On Windows this also needs the Microsoft C++ Build Tools,
   which the Rust installer offers to set up.
2. Install FFmpeg 8.1 or newer, for example with `winget install Gyan.FFmpeg`.
3. Clone the repository and run it:

   ```
   git clone https://github.com/Na3cy/Hermium.git
   cd Hermium
   cargo run
   ```

## Making a change

1. Create a branch from `main` with a short, descriptive name, for example `feat/replay-buffer`
   or `fix/settings-typo`. Never commit straight to `main`.
2. Make your change in small commits. Write commit messages in the imperative mood,
   for example "Add hotkey to save a clip".
3. Before you push, run the same checks CI runs:

   ```
   cargo fmt
   cargo clippy --all-targets -- -D warnings
   cargo test
   ```

4. If users will notice the change, add a line to [CHANGELOG.md](CHANGELOG.md) under "Unreleased".
5. Push your branch and open a pull request. Fill in the template, and wait for CI to pass
   and a maintainer to review.

## Design rules

These keep Hermium light and safe:

- **No injection into game processes.** Capture only through Windows Graphics Capture, so
  anti-cheat software has nothing to complain about.
- **Keep frames on the GPU** and store only encoded video.
- **Saving a clip must be instant:** join recorded pieces, never re-encode.
- **Low memory:** the background service should stay under about 50 MB of RAM.
- **No accounts, social features or uploads.**

## Code of conduct

By taking part you agree to follow our [Code of Conduct](CODE_OF_CONDUCT.md).
