# Testing beyond the release checks

The checks for every release are in [AGENTS.md](AGENTS.md) and `scripts/release/`. This page holds the ways to test what they do not cover, and the traps met on the way. Paths describe the owner's Mac as of 1 January 2027.

## Windows from the Mac

- **CI** (`.github/workflows/windows.yml`) runs Clippy, the tests and a release build on real Windows for every push to `main` and `feature/**`. Rust is pinned to the version of the Mac. Text is taller there than on a Mac, so the layout test `cards_hold_their_contents` can fail only on Windows.
- **CrossOver** runs the packed program: bottle `BookSpliceTest`, with the release in `C:\BookSplice\BookSplice-Beta`, a fresh build in `C:\BookSplice\Dev` and test books beside them. `target/scratch/win/mcp-wine.mjs` in the main checkout drives `BookSplice.exe --mcp`. Catalog search and the updater fail there because Wine has no `curl.exe`; that is not an error of BookSplice.
- The window and the updater have never been tried on real Windows. Say so in the notes of a release.
- Tests must not assume `/` in paths.

## Desktop app

- **Pictures of the window without a screen:** `BOOKSPLICE_SHOTS=<folder> BOOKSPLICE_SHOT_EPUB=<copy.epub> cargo test shots -- --ignored`, with `BOOKSPLICE_SHOT_RU=1` for Russian (`src/shot.rs`).
- **Updater:** run `BookSplice.app/Contents/MacOS/BookSplice --update` in a copy of the app in a scratch folder. `BOOKSPLICE_UPDATE_FROM=<older version>` pretends an older version. It installs the real latest release of the same channel. GitHub caches the list of releases for a minute, so right after publishing the answer can still be "up to date".
- **Trash:** run the ignored tests with `TMPDIR` on a small mounted disk image, so that the owner's Trash is not used.
- **File panels:** automated checks never open one. `target/scratch/nested` repeats the crash of macOS 27 without a window.

## Smoke tests

- `plugin/smoke.mjs` makes its audio with Homebrew's FFmpeg. Do not put `target/media/mac` first on `PATH` for it.
- `update-smoke.mjs` can fail once under load. Run it again alone before looking for a cause.
- In zsh, `node $s` with `s="smoke.mjs iphone"` passes one argument, and Node then looks for a file of that name.
- Wikidata answers 429 after a few requests, and MusicBrainz often 503. Both mean "busy", not "not found".

## ChatGPT plugin

- Test the installation with a temporary `CODEX_HOME`.
- After an update only a new chat uses the new plugin; older chats keep their old process.
- Prompts can be tried with `codex exec --ephemeral`. This spends the owner's Codex limit: seven runs in one day used it up.
