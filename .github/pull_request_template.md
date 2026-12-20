## What does this change?

<!-- A short description, and the issue it fixes, for example "Fixes #12". -->

## How was it tested?

<!-- For example: "cargo test passes, and I recorded a 30 second clip on an RTX 3060." -->

## Checklist

- [ ] `cargo fmt --all --check` passes
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings` passes
- [ ] `cargo test --workspace --locked` passes
- [ ] If recording, saving, shrinking or a window changed: `.\scripts\check-ram.ps1` passes (under 150 MB)
- [ ] I added a line to `CHANGELOG.md` under "Unreleased" (if users will notice the change)
