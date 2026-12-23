# Contributing

Bug reports, ideas and pull requests are welcome, in English or Italian. For anything large, open an issue first so we can agree on the approach.

## Layout

| Path | What it does |
| --- | --- |
| `crates/core` | What a clip is, how it is stored, searched and expired. No UI, fully tested |
| `crates/app/src/app.rs` | Connects pasteboard, menu bar icon, panel and settings |
| `crates/app/src/pasteboard.rs` | Reads and writes the pasteboard |
| `crates/app/src/panel.rs`, `preview.rs`, `views.rs` | The panel, the side preview and their parts |
| `crates/app/src/prefs.rs` | Settings window |
| `crates/app/src/system.rs` | Global shortcut, synthetic ⌘V, permissions |
| `crates/app/src/images.rs` | Thumbnails and PNG conversion with ImageIO |
| `crates/app/src/selftest.rs` | Tests that drive the real app |

[docs/design.md](docs/design.md) explains why it is built this way.

## Rules that keep it light

- Never load the whole history. The list holds identifiers and asks for a clip when its row becomes visible.
- Never keep a full-size decoded image. Ask ImageIO for the size you need.
- Windows are built when they open and dropped when they close.
- No web views, and think twice before adding a dependency.

## Checks

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace

cargo build --release -p clipstack --features self-test
target/release/clipstack --self-test screenshots   # behaviour, saves screenshots
target/release/clipstack --self-test --memory      # memory limits
target/release/clipstack --self-test --keys        # real key presses, needs Accessibility
```

The self-tests use a private pasteboard and a temporary history, so they never touch your own. Windows appear on screen for a few seconds. CI runs everything except `--keys`.

Interface text goes through `tr("English", "Italiano")`: please fill in both.

## Release

1. Update `version` in `Cargo.toml`, run `cargo check`, and add the changes to `CHANGELOG.md`.
2. Commit, then push a tag such as `v0.2.0`. GitHub Actions builds the universal app and publishes it.
