---
name: build
description: Build, type-check or test AI Bridge (Node backend, React WebView, Kotlin JetBrains plugin, ai-bridge CLI) through bash ./scripts/build.sh, choosing the right command, its prerequisites (JDK 17, pinned pnpm, Python 3 for packaging) and path-limited test runs. Use whenever something has to be built, compiled, linted or tested. Trigger on: build, compile, rebuild, type-check, lint, run the tests, make the plugin zip, derle, derleme, testleri çalıştır.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# build — Build, Lint and Test AI Bridge

Picks the right `scripts/build.sh` command for the job, makes sure its prerequisites are met, and reports the result as
`command → pass/fail counts`. [CLAUDE.md](../../../CLAUDE.md) ("Build Commands") is the reference; this skill is the procedure.

## Rules

- **Every build and test goes through `bash ./scripts/build.sh <command>`.** Do not compose `pnpm`, `cargo` or `./gradlew`
  commands yourself, and do not `cd` — the script resolves paths with `pnpm -C` and `gradlew -p`.
  `bash ./scripts/build.sh -h` prints the full list. If a command you need is missing, propose adding a `case` to the script.
- **Windows: run it from Git Bash.** In PowerShell a plain `bash` opens WSL, which is the wrong environment.
- **One Gradle run at a time.** Gradle also runs the pnpm installs and builds (`buildWebviewFrontend`, `buildNodeBackend`),
  so two parallel Gradle commands fight over `node_modules/` and `build/`. Backend and WebView commands without Gradle can
  run alongside it.
- Run from the repository root.

## What to run

| Goal | Command |
|---|---|
| Build the backend / the WebView | `bash ./scripts/build.sh be-build` / `wv-build` |
| Build the plugin (Gradle `build`: compile, tests, packaging checks) | `bash ./scripts/build.sh build` |
| Backend + WebView + plugin | `bash ./scripts/build.sh full-build` |
| Distribution build (backend + WebView + `buildPlugin`) | `bash ./scripts/build.sh dist` |
| Type-check and lint (tsc, then ESLint) the backend / the WebView | `bash ./scripts/build.sh be-lint` / `wv-lint` |
| Backend tests (vitest) | `bash ./scripts/build.sh be-test` |
| One backend test file or filter (path relative to `backend/`) | `bash ./scripts/build.sh be-test src/core/__tests__/foo.test.ts` |
| WebView tests (vitest) | `bash ./scripts/build.sh wv-test` |
| One WebView test file or filter (path relative to `webview/`) | `bash ./scripts/build.sh wv-test src/pages/ChatPage` |
| Kotlin tests | `bash ./scripts/build.sh test` — add `--rerun` to ignore Gradle's up-to-date cache |
| One Kotlin test class | `bash ./scripts/build.sh test --tests '*FooTest*'` |
| CLI (`ai-bridge`) bats tests | `bash ./scripts/build.sh cli-test` (all files) or `cli-test cli/test/x.bats` |
| JetBrains Plugin Verifier | `bash ./scripts/build.sh verify-plugin` (downloads several IDEs; slow, needs network) |
| Plugin ZIP only | `bash ./scripts/build.sh build-plugin` → `build/distributions/ai-bridge-<ver>.zip` |
| Standalone runtime archive | `bash ./scripts/build.sh standalone-tgz` (needs `be-build` + `wv-build` first) |
| CLI archive | `bash ./scripts/build.sh ai-bridge-cli-tgz` |
| Corresponding-source archive | `bash ./scripts/build.sh source-zip` (needs Python 3) |
| Update-repository script tests | `bash ./scripts/build.sh update-repo-test` (needs Python 3.11+) |
| Reset caches and build outputs | `bash ./scripts/build.sh clear-cache` (also after a `verifyBuildVersions` mismatch) |

For a change limited to one layer, run that layer's lint and tests, not everything. The three layers are separate:
WebView (`wv-lint`, `wv-test`), backend (`be-lint`, `be-test`), Kotlin (`test`).

## Prerequisites

- **JDK 17 for Gradle.** `gradle/gradle-daemon-jvm.properties` makes the Gradle daemon pick a JDK 17 it finds on the machine
  (IntelliJ `~/.jdks`, OS-registered JDKs, SDKMAN), whatever `JAVA_HOME` points to. If no JDK 17 is installed, Gradle fails
  with a toolchain message: install one (an IDE-downloaded JDK in `~/.jdks` counts), do not change the file.
- **pnpm at the pinned version.** `packageManager` in `backend/package.json` and `webview/package.json` names the pnpm
  version (currently `pnpm@11.17.0`). Enable it with `corepack enable` if `pnpm -v` differs.
- **Node.js** 22.13+ on `PATH` (pnpm 11 needs it; the backend bundle itself targets Node 18 or newer).
- **Python 3 for packaging (3.11+ for update-repo-test and release-site).** `source-zip`, `update-repo-test` and `release-site` use the resolver in
  `scripts/resolve-python.sh`, which tries `python3`, `python` and `py -3` and runs each to check that it really is Python
  (the Windows Store `python3` alias is on `PATH` but does not run anything).
- **Rust is optional.** Without a Rust toolchain the backend is built without the native Windows job helper
  (`ai-bridge-job.exe`); `be-native-test` needs Rust and runs on Windows only.
- CLI tests use the vendored bats-core at `cli/test/bats-core`, which is tracked in the repository; no submodule init is needed.

## Artifacts

| Command | Output |
|---|---|
| `build-plugin` / `dist` | `build/distributions/ai-bridge-<ver>.zip` |
| `standalone-tgz` | `dist/ai-bridge-standalone-v<ver>.tgz` — the name is a public contract, `cli/lib/runtime.sh` downloads it |
| `ai-bridge-cli-tgz` | `dist/ai-bridge-cli-v<ver>.tar.gz` |
| `source-zip` | `dist/ai-bridge-<ver>-source.zip` |

`<ver>` comes from `pluginVersion` in `gradle.properties` (the CLI archives read `backend/package.json`); the three
version fields must agree.

## Pitfalls

- `build.gradle.kts` is committed with **CRLF** line endings (so are a few other files; shell scripts are LF, see
  `.gitattributes`). Edit them with the editor tools only: `sed -i` and text-mode rewrites turn every line into LF and
  produce a whole-file diff. Check with `git diff --stat <file>` that only the intended lines changed.
- `verifyBuildVersions` fails with a version mismatch when `webview/dist` or `backend/dist` was built for another
  `pluginVersion`: run `clear-cache`, then build again.
- A first run installs dependencies and downloads the IDE for Gradle; it is much slower than later runs. Do not abort it.
- Long paths on Windows: if git complains, use `git -c core.longpaths=true …`.

## Report

Answer with one line per command you ran: `command → pass/fail`, with the counts when the runner prints them (for example
`be-test → 2449 passed, 0 failed, 45 skipped`). For a failure, give the first failing test or error and the file it points to,
not the whole log.
