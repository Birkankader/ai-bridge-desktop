---
name: build
description: Build, type-check or test AI Bridge (the Rust core and Tauri app in desktop/, the React WebView in webview/) through bash ./scripts/build.sh, choosing the right command, its prerequisites (Rust 1.88, pinned pnpm, Python 3 for packaging) and path-limited test runs. Use whenever something has to be built, compiled, linted or tested. Trigger on: build, compile, rebuild, type-check, lint, run the tests, make the installer, derle, derleme, testleri çalıştır.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# build — Build, Lint and Test AI Bridge

Picks the right `scripts/build.sh` command for the job, makes sure its prerequisites are met, and reports the result as
`command → pass/fail counts`. [CLAUDE.md](../../../CLAUDE.md) ("Build Commands") is the reference; this skill is the procedure.

## Rules

- **Every build and test goes through `bash ./scripts/build.sh <command>`.** Do not compose `pnpm`, `cargo` or `tauri`
  commands yourself, and do not `cd` — the script resolves paths with `pnpm -C` and `cargo --manifest-path`.
  `bash ./scripts/build.sh -h` prints the full list. If a command you need is missing, propose adding a `case` to the script.
- **Windows: run it from Git Bash.** In PowerShell a plain `bash` opens WSL, which is the wrong environment.
- **One `desktop-*` command at a time.** Cargo locks `desktop/target/`, so two Rust commands started together only wait for
  each other (and `desktop-dev` keeps the lock while it runs). WebView commands (`wv-*`) can run alongside them.
- Run from the repository root.

## What to run

| Goal | Command |
|---|---|
| Build the WebView (Vite → `webview/dist`) | `bash ./scripts/build.sh wv-build` |
| Type-check and lint the WebView (tsc, then ESLint) | `bash ./scripts/build.sh wv-lint` (`wv-tsc` for the type-check alone) |
| WebView tests (vitest) | `bash ./scripts/build.sh wv-test` |
| One WebView test file or filter (path relative to `webview/`) | `bash ./scripts/build.sh wv-test src/pages/ChatPage` |
| Rust format check and clippy (`-D warnings`) | `bash ./scripts/build.sh desktop-lint` |
| Format Rust workspace sources | `bash ./scripts/build.sh desktop-format` |
| Rust tests, then clippy | `bash ./scripts/build.sh desktop-test` |
| Rust tests whose name matches a filter (extra arguments go to `cargo test`) | `bash ./scripts/build.sh desktop-test chat_wsl` |
| Run the app in development (Vite dev server + `tauri dev`) | `bash ./scripts/build.sh desktop-dev` |
| Windows installer | `bash ./scripts/build.sh desktop-build` → `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe` |
| Check or write the app version in the two `package.json` files | `bash ./scripts/build.sh desktop-version [--check]` |
| Corresponding-source archive | `bash ./scripts/build.sh source-zip` (needs Python 3). It runs `source-zip-check` on the zip itself and deletes a zip that fails |
| Check a source zip: it holds exactly the files `source-zip` packs (none missing, no file entry that is not in that list; the scripts its `build.sh` needs are among them), `build.sh -h` runs from it, and an archive that fails is deleted | `bash ./scripts/build.sh source-zip-check <zip>` — on a failure it names what is missing or extra, deletes the zip and exits 1 |
| Script tests: every `scripts/test/*.test.sh` (`release-desktop`, the updater configuration, `source-zip`, the secret key scan of [/precheck](../precheck/SKILL.md)) | `bash ./scripts/build.sh script-test` — run it after any change to `scripts/` |
| Prepare or publish a release on GitHub Releases (`Birkankader/ai-bridge-releases`) | `bash ./scripts/build.sh release-desktop …` — this is [/deploy](../deploy/SKILL.md), not a build |
| Delete only the workspace crates' own build outputs (every version, incremental included), keeping the dependencies | `bash ./scripts/build.sh desktop-clean` (`--dry-run` to see them); CI runs it after restoring its cache |
| Reset caches and build outputs | `bash ./scripts/build.sh clear-cache` |

For a change limited to one layer, run that layer's lint and tests, not everything. The layers are separate: WebView
(`wv-lint`, `wv-test`), Rust (`desktop-lint`, `desktop-test`) and scripts (`script-test`). CI runs all of them on Ubuntu and
Windows.

## Prerequisites

- **Rust 1.88** (the MSVC toolchain on Windows). `rust-version = "1.88"` in `desktop/Cargo.toml` and `RUST_VERSION` in CI
  pin it. **Do not change the toolchain**: Tauri 2.12 needs 1.90, so the project stays on Tauri 2.11, and
  `desktop/.cargo/config.toml` (`incompatible-rust-versions = "fallback"`) makes Cargo pick crate versions that build on 1.88.
- **pnpm at the pinned version.** `packageManager` in `webview/package.json` and `desktop/package.json` names the pnpm
  version (currently `pnpm@11.17.0`). Enable it with `corepack enable` if `pnpm -v` differs.
- **Node.js** 22.13+ on `PATH` (pnpm 11 needs it; 24 in CI). `release-desktop` and the updater configuration check also read JSON with `node -e`.
- **The Tauri CLI** is pinned in `desktop/package.json` (`@tauri-apps/cli` 2.11.5). The first `desktop-*` command that needs
  it installs it (`pnpm -C desktop install --frozen-lockfile`), so that run needs the network.
- **Python 3** for `source-zip` and `release-desktop`. `scripts/resolve-python.sh` tries `python3`, `python` and `py -3` and
  runs each to check that it really is Python (the Windows Store `python3` alias is on `PATH` but does not run anything).
- **WebView2 runtime** (Windows) to run the app; Windows 11 has it. On Linux the build needs the packages `ci.yml` installs
  (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `patchelf`).
- `desktop-build` builds the Windows NSIS installer and exits with a message on other systems.

## Artifacts

| Command | Output |
|---|---|
| `desktop-build` | `dist/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`, and its `.sig` when `desktop/src-tauri/tauri.updater.conf.json` exists and `TAURI_SIGNING_PRIVATE_KEY` is set |
| `source-zip` | `dist/ai-bridge-desktop-<ver>-source.zip` (only if its `source-zip-check` passed) |
| `release-desktop` (prepare) | `dist/release-<ver>.feed.json` (a beta: `dist/release-<ver>.beta.feed.json`), the feed written only locally: the exact bytes the publish run uploads as `latest.json`; see [/deploy](../deploy/SKILL.md) |

`<ver>` is `[workspace.package] version` in `desktop/Cargo.toml` (`x.y.z`); the two `package.json` files carry a copy. The
setup name and the update feed URL are public contracts: see CLAUDE.md "Distribution Artifacts and Public Contracts".

## Pitfalls

- **Version mismatch.** Every `desktop-*` command first checks that `desktop/package.json` and `webview/package.json` have
  the version of `desktop/Cargo.toml`, and fails with `… has version 'x', desktop/Cargo.toml has y`. Run
  `bash ./scripts/build.sh desktop-version`.
- **Line endings.** A few source files are **CRLF** (`git ls-files --eol -co --exclude-standard | grep crlf` lists them);
  shell scripts are LF (see `.gitattributes`). Edit CRLF files with the editor tools only: `sed -i` and text-mode rewrites
  turn every line into LF and produce a whole-file diff. Check with `git diff --stat <file>` that only the intended lines
  changed.
- **The first build is slow.** A first `desktop-test`, `desktop-dev` or `desktop-build` compiles the whole Rust workspace,
  and `desktop-build` also builds the helper program in release. Do not abort it.
- **Tests never use the real `claude`.** The Rust tests run a fake CLI (`fake-claude`). Do not point an end-to-end run at
  the real `claude` and your real `~/.claude`: a CLI started by an agent can inherit a session token and wipe the stored
  login. Use a mock API and a sandbox config directory.
- **Long paths on Windows**: if git complains, use `git -c core.longpaths=true …`.

## Report

Answer with one line per command you ran: `command → pass/fail`, with the counts when the runner prints them (for example
`wv-test → <N> passed, 0 failed` or `desktop-test → <N> passed, 0 failed`). For a failure, give the first failing test or
error and the file it points to, not the whole log.
