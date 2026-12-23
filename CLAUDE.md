# ClipStack

Read `CONTRIBUTING.md` for the layout, the memory rules and the checks to run, and `docs/design.md` before changing how things work.

- Memory use is the main feature. After touching the list, images or storage, run `--self-test --memory`.
- Tests use made-up data on a private pasteboard. Never read the user's real clipboard or history.
- Interface text needs both languages: `tr("English", "Italiano")`.
- Keep `README.md` and `README.it.md` in step.
