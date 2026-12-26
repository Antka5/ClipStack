# Contributing

Bug reports, ideas and pull requests are welcome, in English or Italian. For anything large, open an issue first so we can agree on the approach.

## Layout

| Path | What it does |
| --- | --- |
| `crates/core` | What a clip is, how it is stored, searched and expired. No UI, fully tested |
| `crates/core/src/secrets.rs`, `hidden.rs` | Recognizes keys and card numbers, and holds them only in memory |
| `crates/core/src/finding.rs` | Reads the list, and finds the clips that have the words of a search |
| `crates/core/src/rescue.rs`, `erasing.rs` | Takes clips out of a damaged history, and off the disk |
| `crates/core/src/maccy.rs`, `crates/app/src/maccy.rs` | Imports the history of Maccy: the first reads and stores it, the second does it a step at a time and says how it went |
| `crates/app/src/app.rs` | Connects pasteboard, menu bar icon, panel and settings |
| `crates/app/src/alone.rs` | Lets only one copy of the app use a history |
| `crates/app/src/pasteboard.rs` | Says what is on the pasteboard, and writes it |
| `crates/app/src/incoming.rs` | Reads what was copied, on a thread of its own |
| `crates/app/src/queue.rs` | Several clips pasted one by one |
| `crates/app/src/panel.rs`, `preview.rs`, `views.rs` | The panel, the side preview and their parts |
| `crates/app/src/editor.rs` | The window to change a text, or to write a new one |
| `crates/app/src/prefs.rs` | Settings window |
| `crates/app/src/settings_file.rs` | Exports the settings to a file and imports them, and keeps a copy next to the history |
| `crates/app/src/voice.rs` | What VoiceOver says about clips and about what was done |
| `crates/app/src/update.rs`, `update_window.rs` | Finds, checks and installs new versions |
| `crates/app/src/login.rs` | Opens the app at login |
| `crates/app/src/uninstall.rs` | Moves the app to the Trash, with its data if the user wants so |
| `crates/app/src/share.rs` | The share menu, in a process of its own |
| `crates/app/src/system.rs` | Global shortcut, synthetic ⌘V, permissions |
| `crates/app/src/sounds.rs` | The sounds of a copy, made by `scripts/make-sounds.py` |
| `crates/app/src/strings/` | The texts, one file per language, and the choice of language |
| `crates/app/src/images.rs` | Thumbnails and PNG conversion with ImageIO |
| `crates/app/src/reader.rs` | Reads the text in images, in a process of its own |
| `crates/app/src/selftest/` | Tests that drive the real app. `mod.rs` starts them and has the list of the steps, `helpers.rs` what more than one file uses, and each of the others is about one subject |
| `site/` | The web page |
| `trailer/` | The film of the README and of the web page, made with code |

[docs/design.md](docs/design.md) explains why it is built this way.

## Rules that keep it light

- Never load the whole history. The list holds identifiers and asks for a clip when its row becomes visible.
- Never keep a full-size decoded image. Ask ImageIO for the size you need. Only the process that reads the text in images decodes them whole.
- Windows are built when they open and dropped when they close.
- Never read the contents of a copy on the main thread, nor with `NSPasteboard`, which keeps them. `incoming.rs` does it.
- No web views, and think twice before adding a dependency.

## Checks

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace

cargo build --release -p copylatch --features self-test
target/release/copylatch --self-test screenshots   # behaviour, saves screenshots
target/release/copylatch --self-test --languages screenshots   # texts that do not fit, in every language
target/release/copylatch --self-test --memory      # memory limits
target/release/copylatch --self-test --keys        # real key presses, needs Accessibility
target/release/copylatch --self-test --share-menu  # the real share menu, chooses nothing
```

The self-tests use a private pasteboard and a temporary history, so they never touch your own. Built without `--features self-test`, the app refuses `--self-test` instead of opening on your history. Their windows stay behind the desktop picture and never take the keyboard, so you can keep working. If one ever got it, the run would stop there.

- `--visible`, before the screenshot folder, shows the windows. CI uses it, because only then can the tests tell who has the keyboard. Take screenshots for the README this way too: hidden windows have slightly different colors.
- `--only editing,naming`, before the folder, runs those steps alone. Their names are in `run`, in `crates/app/src/selftest/mod.rs`. Several of these can run at the same time. `--from commands` and `--until commands` run the steps from that one on, and those before it: CI does each half on its own Mac.
- `--memory --large` only measures large copies from another app.
- `--memory --import` only measures an import from Maccy.
- `-AppleShowScrollBars Always`, before `--self-test`, shows scroll bars all the time and takes room for them, as macOS does with a mouse and as it is on CI.
- `--keys` and `--share-menu` always need the screen and the keyboard, the first for a few seconds and the second for less than a minute. CI does not run them.

`./scripts/test-login.sh target/release/copylatch` tries opening at login, with made-up apps that it removes at the end. macOS shows a banner when they are added.

Two more things need a screen of their own, so they have a workflow each. Start them from the Actions tab, or by pushing a branch:

- **Pictures for the README**, `demo/anything`: films the animation of `docs/features.md` again with `./scripts/make-demo.sh` and takes the pictures of the panel, light and dark. The three `listing-` pictures, with the panel under its icon in the real menu bar, are for the directories of apps. Run it when the panel changes, look at what it made and put the ones of the pages in `docs/images`. On your own Mac the script covers part of the screen for about ten seconds.
- **Compare memory**, `compare/anything`: measures Copylatch and Maccy side by side with `scripts/compare-memory.swift`, for [docs/comparison.md](docs/comparison.md). It takes about half an hour.

## Languages

Every text of the interface is in `crates/app/src/strings/`, one file per language, and the code reads it with `tr()`. `en.rs` explains where each text appears. A text missing from a language does not compile: if you add one and do not speak them all, translate it as well as you can and say so in the pull request.

Corrections from native speakers are very welcome. You can edit the file of your language directly on GitHub.

To add a language, follow the steps at the top of `en.rs`, then run the self-test with `--languages`: it opens every window in every language, finds the texts that do not fit and saves the pictures.

## VoiceOver

- A control needs a name: its title, or `setAccessibilityLabel`. The self-tests look for those without one.
- What can be done with a clip goes in its menu, in `add_actions` of `panel.rs`. VoiceOver offers it on the row by itself.
- What a clip has to say goes in `voice::clip`, short, and before the app and the date only if it helps to choose.
- When something happens that only the eyes would notice, say it with `voice::say`.

The self-tests write down what would be said and never turn VoiceOver on. How it sounds has to be tried by hand.

## Release

1. Update `version` in `Cargo.toml`, run `cargo check`, and add the changes to `CHANGELOG.md`.
2. Once that is on `main`, push a tag such as `v0.4.0`. It cannot be moved or deleted afterwards, so if something is wrong the fix is a new version.
3. `release.yml` builds the universal app, without the certificate. Then it waits: a maintainer opens the run on GitHub, checks that the tag is on `main` and approves the job `sign`.
4. The app is signed and published as a disk image, for people, and as a zip, for updates. Installed copies look for `Copylatch-<version>.zip`, so keep that name. It stays a draft, which only maintainers see, until both files are there. Then it is published and GitHub lets nobody change it. If a job fails, run it again: it goes on with the draft, or changes nothing if the version is already out. Never delete a published version: its tag could not be used again.

`gh attestation verify <file> --repo Antka5/Copylatch` says whether a file comes from this repository. Add `--signer-workflow Antka5/Copylatch/.github/workflows/release.yml` to accept only what this workflow made. There are no `.sha256` files because they only prove that a file is the one next to them: whoever changes one can change the other.

The section of `CHANGELOG.md` becomes the text of the update window, so write it for users: at most five points of at most 15 words, first what one can now do and last the fixes. Anything longer goes under a line `### Details`, where the window stops.

Releases are signed with a self-signed certificate, kept in the `release` environment of the repository. It does not avoid the first-launch warning, which takes a paid Apple account, but it lets installed copies recognize a genuine update and macOS recognize the app after it. **Installed copies refuse updates signed with any other certificate**, so changing it means asking everyone to download the app again.

Actions are pinned to a commit and the compiler to a version. Dependabot proposes the updates of actions and crates once a month. The compiler in `rust-toolchain.toml` is raised by hand.

Changes to `main` go through a pull request, with both checks passing. The maintainers can merge their own; everyone else needs one approval.
