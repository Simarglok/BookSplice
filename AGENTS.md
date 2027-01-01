# Instructions for agents

BookSplice is a Rust/egui desktop app (macOS, Windows), a web app in `web/` that is built into `docs/` and served by GitHub Pages, and an MCP server (`BookSplice --mcp`). See [README.md](README.md), [web/README.md](web/README.md) and [MCP.md](MCP.md).

## Who decides

- **Beta:** agents decide. Commit, push, merge, tag and publish without asking once every check below passes. Then report what changed and what was not verified.
- **Stable:** only with the owner's explicit approval of that release. A finished beta is not permission, and neither is approval of an earlier release. Until then, stop at the published beta and say what the owner should check by hand. A stable release reaches every user and replaces the stable web app.
- Never change the stable web app (`docs/` outside `docs/beta/`) on `main` for a beta.

## Branches and versions

- Work on a feature branch. `main` holds the stable code and what GitHub Pages serves. Run `git fetch` first: another session may have published a newer beta.
- Betas are `X.Y.Z-beta.N` with tag `vX.Y.Z-beta.N`. A stable release is `X.Y.Z` with tag `vX.Y.Z`. After a stable release the next beta starts a new version.
- BookSplice and BookSplice Beta are two separate apps with separate updates (owner's decision, 1 January 2027): a beta updates only to a newer beta, a stable release only to a newer stable release. Keep both installed in `/Applications`. Betas up to 0.5.1 Beta 5 still turn into a newer stable release.
- The web number ("Web 51") and `CFBundleVersion` grow by one with each release, beta or stable, and never go back.

## Pull requests and merging

Agents open and merge their own pull requests. What may be merged depends on the target:

| Target | What | Who decides |
| --- | --- | --- |
| Feature branch | Code, tests, notes for the next beta | Agent, after the checks pass |
| `main` | Only `docs/beta/` of a published beta | Agent |
| `main` | Only instructions for agents, such as `AGENTS.md` | Agent, when the owner asked for the change |
| `main` | Anything else: app code, `docs/` outside `docs/beta/`, `README.md`, `RELEASE.md` | Owner: this is a stable release |

- Before merging, check the file list of the pull request against this table, and wait for its Windows workflow if it changes code.
- Merge with a merge commit (`gh pr merge --merge`). Never force-push `main` or a shared feature branch.
- Workers branch from the feature branch and open pull requests into it, not into `main`. One agent at a time prepares and publishes a release.
- Before starting a new beta, merge `origin/main` into the feature branch.
- After merging, delete your own short-lived branch. Keep the feature branch and other agents' branches.

## Files to change in a release

| File | Beta | Stable |
| --- | --- | --- |
| `Cargo.toml`, then `cargo update --offline -p booksplice` | version | version |
| `web/package.json`, `web/package-lock.json` (twice) | version | version |
| `scripts/mac.py` | `CFBundleVersion` | `CFBundleVersion` |
| `web/beta.mjs` | its web number | the stable version, web number and tag it replaces |
| `web/index.html` footer, `web/licenses.mjs` | – | version, web number, tag |
| Notes | `BETA.md`, English and Russian | `RELEASE.md`, English and Russian; `README.md` if features changed |

## Release scripts

`scripts/release/` does the steps below. Run the scripts from the root of the feature branch checkout; each explains its arguments at the top. They read the version from `Cargo.toml` and take build inputs from the main checkout. A fresh worktree first needs links to `web/node_modules` and `scripts/runtime/node_modules` there.

| Step | Script |
| --- | --- |
| Checks before any release | `check.sh`, then `smoke.sh` |
| Packages | `pack.sh` |
| Publishing a beta | `publish-beta.sh`, which also deletes old betas with `prune-betas.sh`; a stable release is published by hand |
| Checks after publishing | `after.sh`; open the live pages yourself |

Change a script together with the section that describes it. Ways to test what the scripts do not cover, and known traps, are in [TESTING.md](TESTING.md).

## Checks before any release

1. `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`, for the Mac and for `x86_64-pc-windows-gnullvm` (clippy and release build).
2. In `web/`: `node prompt-fixtures.mjs`, `node build.mjs`, and for a beta `node beta.mjs`. Then `node --test`, `node --test plugin/bridge.test.mjs`, `ebook-smoke.mjs`, `cover-smoke.mjs` (also with `--fixture`), `plugin/smoke.mjs`, `smoke.mjs`; run the ebook and main smokes with `chrome` and with `iphone`. Run `update-smoke.mjs` alone: it is sensitive to load.
3. Push, and wait for the green Windows workflow of exactly that commit before tagging.

`beta.mjs` refuses a stable version. For a stable release run only `build.mjs`, so `docs/beta/` stays at the last beta.

## Packages

Build inputs are not in git. On the owner's Mac they are in the main checkout, not in worktrees:

| Input | Path |
| --- | --- |
| Static FFmpeg | `target/media/mac`, `target/media/win` |
| Windows toolchain (LLVM-MinGW) | `target/tools/llvm-mingw-*` |
| Dependency notices | `target/notices` |
| Node modules | `web/node_modules`, `scripts/runtime/node_modules` |
| FFmpeg and zlib source archives | `dist/` |

Never delete these inputs, and never remove `target/` or `dist/` as a whole or run a plain `cargo clean` there. Temporary files may be deleted: see [Temporary files](#temporary-files). If an input is missing, stop and say so instead of packing without it.

- **macOS:** `scripts/mac.py` with the static FFmpeg (`target/media/mac`) first on `PATH` and `BOOKSPLICE_NOTICES` set to the folder of dependency notices. Otherwise it silently packs Homebrew's FFmpeg and leaves out the licenses. The last line must end in `2`, and `Resources/Licenses` must have the FFmpeg, zlib and Rust notices plus everything in `notices/`. Verify with `codesign --verify --deep --strict`.
- **Windows:** the folder `BookSplice-Beta` or `BookSplice-Windows` with the exe, `ffmpeg.exe`, `ffprobe.exe`, `libunwind.dll`, `LLVM-LICENSE.txt`, `Licenses/`, `MCP.md`, `README.md` (`BETA.md` for a beta), `BookSplice-Local` (`node web/plugin/package.mjs`) and `BookSplice-Runtime` (`node scripts/runtime/bundle.cjs <folder>`). Regenerate both of these for every release: old copies keep working files out of date without any error. `BookSplice-Runtime` must equal the one inside the macOS app.
- Zip with `ditto -c -k --keepParent`; add `--norsrc --noextattr` for the Windows and web archives.
- Asset names. The updater finds archives by the ending, so keep it:
  - beta: `BookSplice-<version>-macOS-arm64.zip`, `BookSplice-<version>-Windows-x64.zip`, `BookSplice-<version>-Web<N>.zip`;
  - stable: `BookSplice-macOS-arm64.zip`, `BookSplice-Windows-x64.zip`;
  - both: the FFmpeg and zlib source archives and `SHA256.txt`.
- Compare the file lists with the previous release before publishing.

## Publishing a beta

1. Commit and push the feature branch, wait for the Windows workflow, build the packages from that commit.
2. Create an annotated tag on that commit and push it.
3. `gh release create vX.Y.Z-beta.N --prerelease --latest=false --notes-file BETA.md` with all assets.
4. Open a pull request into `main` that changes only `docs/beta/`, and merge it.
5. Do the checks after publishing.

### Old betas

Only the three newest betas are kept, of all versions together (owner's decision, 1 January 2027): as releases on GitHub, where their tags always stay, and as `dist/release-<version>` in the main checkout. `prune-betas.sh` deletes the older ones in both places without asking; `publish-beta.sh` and `after.sh` run it, and `--check` only looks. All stable releases stay in both places.

## Publishing a stable release

1. Start from the last published beta. Nothing but the version, notes and documentation should change after it; other changes need another beta first.
2. Merge `origin/main` into the feature branch. `docs/beta/` must stay identical to `main`.
3. Commit "Release BookSplice X.Y.Z", push, wait for the Windows workflow, build the packages.
4. Open a pull request from the feature branch into `main` and merge it with a merge commit. The tree of `main` must equal the branch.
5. Create the annotated tag `vX.Y.Z` on `main` and push it.
6. `gh release create vX.Y.Z --latest --notes-file RELEASE.md` with all assets.
7. Do the checks after publishing, including an update from the previous stable release. The last beta must not offer the stable release.
8. Keep the betas: the beta app is updated from them. See [Old betas](#old-betas).

## Checks after publishing

- Download the assets and run `shasum -a 256 -c SHA256.txt`.
- `gh release view` without a tag must show the last stable release as Latest.
- Unpack an older app into a scratch folder, run `BookSplice --update` there, then check the version and the signature.
- Open both live pages: `/BookSplice/` must show the stable version and `/BookSplice/beta/` the beta version.

## Where things live

This describes the owner's Mac as of 24 December 2026. Check that a path still exists before relying on it.

| What | Where |
| --- | --- |
| Main checkout | `~/Git/BookSplice` |
| Build inputs | see [Packages](#packages) |
| Archives of stable releases | `dist/release-<version>` in the main checkout; the next Windows folder takes FFmpeg, `libunwind.dll` and `Licenses/` from the latest one |
| Reusable test scripts | `target/scratch` in the main checkout: `win/` (Windows build under CrossOver), `nested/` (file panel crash), `live-catalog.mjs` |
| Installed apps | `/Applications/BookSplice.app` (`local.booksplice.app`) and `/Applications/BookSplice Beta.app` (`local.booksplice.beta`) |
| MCP server for Claude and Codex | both start `/Applications/BookSplice Beta.app`: `~/.claude.json`, `~/.codex/config.toml`, and `scripts/mcp.py` of the `booksplice-library` skill |
| App settings | `~/Library/Application Support/BookSplice` |
| ChatGPT plugin, installed copy | `~/.codex/plugins/cache/booksplice-local` |
| ChatGPT plugin, registration | `~/.codex/config.toml`, sections `plugins."booksplice@booksplice-local"` and `marketplaces.booksplice-local` |
| ChatGPT plugin, source catalog | `Contents/Resources/BookSplice-Local` inside the app it was installed from; normally `/Applications/BookSplice.app` |
| Plugin sockets | `~/.booksplice-local` |
| Windows test bottle | `~/Library/Application Support/CrossOver/Bottles/BookSpliceTest` |

- The owner uses the metadata search through ChatGPT, so the plugin must keep working, even though the project itself is not developed in Codex.
- Install the plugin only from an app in `/Applications`, never from `dist/`, `target/` or a worktree: Codex keeps pointing at that folder. For tests, use a temporary `CODEX_HOME`.
- `target/`, `dist/` and `node_modules` are not in git. Removing a worktree deletes its copies for good.

### Temporary files

Agents may delete these without asking, in the main checkout and in worktrees:

- Compiler caches: `debug/`, `release/`, `wincheck/`, `check/debug/` and `x86_64-pc-windows-*/` (also `check/x86_64-pc-windows-*/`) inside `target/`. They are rebuilt by the next build, which then starts from zero.
- Leftovers of the smoke tests: `target/booksplice-desktop-*` and `target/target-web-*`.
- Files and folders that you created yourself in `target/scratch` for the current task.

Before deleting:

- Make sure that no `cargo` or `rustc` is running and that no process uses the folder. Other agents may be building.
- Look inside. Keep anything that the current sources cannot rebuild, such as `rolescheck` and `selection-probe` in `target/release`.
- Delete by exact path, without wildcards over `target/` or `target/scratch`: the latter also holds git worktrees, test scripts and library materials.

Everything else outside git, including `dist/` apart from [old betas](#old-betas), needs the owner's consent and the steps below.

### Before deleting files outside git

Lesson from 24 December 2026: an old beta app was deleted from `dist/`, but the ChatGPT plugin was still registered from inside it, and the plugin had to be reinstalled.

1. List what will be deleted and look inside. Anything that is not a build result, such as a settings backup, needs a separate decision.
2. Check that nothing points at it. Search for the path in `~/.codex/config.toml`, `~/.claude.json`, `~/.claude/settings.json` and `target/scratch`, and check for running processes. Print only the matching lines: these files may hold secrets.
3. If something does, move it to the installed app first, or tell the owner what will break and ask.
4. Copy what is still needed to the main checkout and compare the copies.
5. After deleting, repeat the search from step 2.

To repair the plugin: in the installed app, open **Find metadata**, then **Ask ChatGPT (experimental)**, and press **Reinstall**. **Diagnostics** there must show the catalog inside `/Applications/BookSplice.app`.

## UI/UX

- **Web app (`web/`):** consult the `modern-web-guidance` plugin before changing HTML, CSS or browser JavaScript. Use `frontend-design` only for new screens or a redesign, and keep the existing look otherwise.
- Check web changes with `chrome-devtools-mcp` at phone and desktop widths. This does not replace the smoke tests.
- If a plugin is not available, continue without it and say so in the report.
- **Desktop app:** it is Rust/egui, so these web plugins do not apply to it.
- On phones and tablets, buttons, fields, ticks and links in the web app are at least 44 px high.
- Controls in the desktop app have names for VoiceOver and Narrator.
- The desktop layout must fit small windows.

## Safety

- Never overwrite or edit the user's books. Read real libraries only; test on copies in `target/scratch`.
- Do not start the app window or open native panels on the owner's screen without asking. `BookSplice --version` opens the window.
- Open native file panels only through `src/dialog.rs`.
- The MCP server never replaces files. The desktop app replaces an ebook only after the system asks, and the old file goes to the Trash.
- Do not run `cargo fmt`: it reformats ported files (`src/jxr.rs`, `src/pack.rs`). Use `rustfmt --edition 2021 <file>` and check `git status`.
- New web files must also be listed in `web/plugin/server.mjs`.
- Put notices for new dependencies and ported code in `notices/`.
