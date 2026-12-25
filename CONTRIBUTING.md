# Contributing to AI Bridge

AI Bridge began as a fork of Swttch v0.30.1 (see [COMMUNITY_NOTICE.md](COMMUNITY_NOTICE.md)); its Rust core and built-in agent runtime were written for the desktop app. It was a JetBrains plugin until the move to a desktop app in 0.13 (the last plugin source is commit `e74c71a`).

Never commit an organization's details (hosts, addresses, people, project or issue keys, or descriptions of its code base): a build made for one organization takes them from the git-ignored `desktop/organization/` folder. See "Organization builds" in [AGENTS.md](AGENTS.md).

Thank you for your interest in contributing! This guide will help you get started.

## Table of Contents

- [Prerequisites](#prerequisites)
- [Project Architecture](#project-architecture)
- [Development Setup](#development-setup)
- [Build Commands](#build-commands)
- [Build Artifacts and User Data](#build-artifacts-and-user-data)
- [Development Workflow](#development-workflow)
- [Code Style](#code-style)
- [Core Principles](#core-principles)
- [Submitting Changes](#submitting-changes)

## Prerequisites

| Tool | Version | Notes |
|------|---------|-------|
| **Rust** (cargo) | 1.88 | The pinned toolchain (`rust-version` in `desktop/Cargo.toml`, `RUST_VERSION` in CI) — do not change it. Tauri 2.12 needs a newer one, so the project stays on Tauri 2.11. On Windows use the MSVC toolchain |
| **Node.js** | >= 22.13 | For the webview and the Tauri CLI (pnpm 11 needs it; 24 is used in CI) |
| **pnpm** | Pinned in `packageManager` | Package manager (`corepack enable`) |
| **Python** | 3 | Only for `source-zip` and `release-desktop`; `python3`, `python` or `py -3` |
| **Claude Code CLI** | >= 1.0.0 | Must be installed and signed in (`claude --version`) to run the app; the tests use a fake CLI and need neither |
| **Git Bash** | Windows only | Run `bash ./scripts/build.sh` from Git Bash; `bash` in PowerShell may start WSL |
| **Linux libraries** | Linux only | The packages `.github/workflows/ci.yml` installs (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libssl-dev`, `patchelf`) |

## Project Architecture

AI Bridge is one process with three layers (the full design is [docs/desktop/ARCHITECTURE.md](docs/desktop/ARCHITECTURE.md)):

```
ai-bridge/
├── desktop/
│   ├── crates/ai-bridge-core/          # Rust — the core, no Tauri: router, Claude CLI driver, sessions, settings, MCP, files, review
│   ├── crates/ai-bridge-agent-tools/   # Rust — helper program: computer-use and web MCP servers, the ACP bridge
│   └── src-tauri/                      # Rust — the Tauri app: IPC, DesktopHost, windows, updater
├── webview/         # React + Vite + Tailwind — the UI, drawn by the OS web view (WebView2 / WebKit)
├── scripts/         # build.sh (the one entry point), release-desktop.sh
└── docs/
```

**Data flow:**

```
AI Bridge (one process)
  ├─ WebView (React)  ── ipc_message / ipc-push ──  Rust core
  └─ Rust core ── trait Host ──▶ DesktopHost (windows, dialogs, notifications, updater)
       └─ spawns the `claude` CLI and streams its JSON lines
```

- The **Rust core** is the only backend. All business logic (sessions, settings, CLI execution, file I/O) lives in `ai-bridge-core`.
- The **WebView** is a pure client. It talks to the core over Tauri IPC with the `MessageType` protocol and never calls the operating system.
- The **Host** (`trait Host`, implemented by `DesktopHost`) is how the core reaches windows, dialogs, notifications, file watching and the updater.

## Development Setup

### 1. Clone and install dependencies

```bash
git clone https://github.com/Birkankader/ai-bridge-desktop.git
cd ai-bridge-desktop

# Install webview dependencies (the Tauri CLI installs itself on first use)
bash ./scripts/build.sh wv-install
```

### 2. Run in development mode

```bash
bash ./scripts/build.sh desktop-dev
```

This starts the Vite dev server for the webview and `tauri dev`, which compiles the Rust workspace and opens the app. The first start compiles everything and is slow. Changes under `webview/` reload live; a change in Rust rebuilds and restarts the app.

The UI only works inside the app: a page opened in a plain browser has no Tauri host to talk to.

### 3. Verify your setup

```bash
# Type-check and lint the webview (tsc, then ESLint)
bash ./scripts/build.sh wv-lint

# Webview tests
bash ./scripts/build.sh wv-test

# Rust: rustfmt check and clippy
bash ./scripts/build.sh desktop-lint

# Rust tests (no network, no real claude)
bash ./scripts/build.sh desktop-test
```

## Build Commands

All builds go through `bash ./scripts/build.sh`. Do **not** run `cd`, `pnpm`, `cargo` or `tauri` directly.

Run `bash ./scripts/build.sh -h` for the full list. Key commands:

| Command | What it does |
|---------|-------------|
| `wv-install` | Install the webview dependencies |
| `wv-build` | Build the webview |
| `wv-lint` | Type-check and lint (ESLint) the webview |
| `wv-test` | Run webview tests (`wv-test-watch` re-runs on file change) |
| `desktop-dev` | Run the app in development (Vite + `tauri dev`) |
| `desktop-lint` | `cargo fmt --check` and clippy with `-D warnings` |
| `desktop-test` | `cargo test --workspace` and clippy with `-D warnings` |
| `desktop-build` | Build the Windows installer into `dist/` |
| `desktop-version` | Copy the app version from `desktop/Cargo.toml` into the two `package.json` files |
| `source-zip` | Build the corresponding-source archive, then check it (`source-zip-check`); a zip that fails the check is deleted |
| `source-zip-check <zip>` | Check an archive: it holds exactly the files `source-zip` packs, and `build.sh -h` runs from it; an archive that fails is deleted |
| `release-desktop` | Prepare a release into `dist/` (`--notes`), then publish exactly that as a GitHub release of `Birkankader/ai-bridge-releases` (`--publish`); see the `/deploy` skill |
| `script-test` | Run every `scripts/test/*.test.sh` (`release-desktop`, the updater configuration checks, `source-zip` and the `precheck` key scan) |
| `clear-cache` | Delete build outputs |

## Build Artifacts and User Data

| Path | Command | Purpose |
|------|---------|---------|
| `dist/ai-bridge-desktop-<version>-windows-<arch>-setup.exe` | `desktop-build` | Windows installer |
| `dist/ai-bridge-desktop-<version>-windows-<arch>-setup.exe.sig` | `desktop-build` | Update signature (only when a signing key is set) |
| `dist/ai-bridge-desktop-<version>-source.zip` | `source-zip` | Matching source code |

Two names are public contracts: the update feed `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json` (with its repository `Birkankader/ai-bridge-releases` and the beta feed of its `beta` release) and the application identifier `com.birkankader.ai-bridge.desktop`. Installed apps poll the one and the updater matches the other — never move or rename them. The private signing key belongs to the maintainer and never enters the repository. Details: [CLAUDE.md](CLAUDE.md) "Distribution Artifacts and Public Contracts".

At runtime AI Bridge keeps its data in `~/.ai-bridge` (per project: `<project>/.ai-bridge/settings.json`). Never rename or move these directories — see “User Data Directory” in [CLAUDE.md](CLAUDE.md).

Environment values for a build go in `.env` files; see [.env.example](.env.example).

## Development Workflow

### Running tests

```bash
# Webview unit tests (extra arguments go to vitest, e.g. a path filter)
bash ./scripts/build.sh wv-test

# Rust tests (core, app crate and helper program)
bash ./scripts/build.sh desktop-test

# Script tests (when scripts/ changed)
bash ./scripts/build.sh script-test

# Watch mode (re-runs on file change)
bash ./scripts/build.sh wv-test-watch
```

The Rust tests are the contract of the core: they run without Tauri, without a network and without a real `claude` (a fake CLI that replays recorded stream-json is part of the fixtures). Never point a test or a script at your real `~/.claude`.

### Logs

The app writes `~/.ai-bridge/logs/desktop.log` and `webview.log`; see [logging.md](logging.md). Settings → Updates & about → Advanced → Developer tools opens the web view's DevTools.

## Code Style

### General

- **Language**: All code, comments, variable names, and commit messages must be in **English**.
- **Exports**: Use named exports. No `export default`.
- **Barrel files** (`index.ts`): Use `export * from './foo'` (wildcard re-export).

### Rust (core, app crate, helper program)

- `desktop-lint` must pass: rustfmt and clippy with warnings as errors.
- Business logic goes in `ai-bridge-core`, never in the app crate: the app crate only maps the core's `Host` calls onto Tauri.
- Everything environmental (windows, dialogs, notifications, the OS opener, watching files) goes through `trait Host`.
- Payloads that come from the CLI are carried as `serde_json::Value`, never re-modelled into structs that drop fields.
- Put tests next to the code (`#[cfg(test)]`) or in `desktop/crates/ai-bridge-core/tests/`.

### React / TypeScript (WebView)

**Props declaration:**

```tsx
interface Props {
  className?: string;
}

export const MyComponent = (props: Props) => {
  const { className } = props;
  // ...
};
```

- Interface name is always `Props`
- Parameter is always `props: Props` (no destructuring in the signature)
- Destructure at the top of the component body

**Styling:** Use Tailwind CSS classes. No inline `style={{}}`.

**Domain models:** Use `class` (not `interface`) for domain objects. Convert plain objects to class instances at system boundaries with `plainToInstance()`.

**File size:** If a component file exceeds ~100 lines, extract it into a folder:

```
MyComponent/
├── index.tsx        # Main component (named export matching folder name)
├── SubPart.tsx      # Extracted sub-component
└── types.ts         # Shared types
```

### Commit Messages

- Written in **English**
- Follow conventional style: `fix:`, `feat:`, `refactor:`, `docs:`, `chore:`, etc.
- Keep the first line under 72 characters

## Core Principles

These principles are non-negotiable and take priority over convenience. See
[CLAUDE.md](CLAUDE.md) for the full rationale.

- **CLI equivalence & no official-SDK dependency.** Anything a user can do from
  the `claude` CLI must be doable from the GUI, and features must be built on the
  public CLI contract — never on the official SDK library or undocumented internal
  protocols. Reference apps (Cursor, etc.) are copied for their **UX only**, not
  for their internal implementation means.
- **Preserve original data structures.** Claude Code's original data (JSONL
  entries, session metadata) must reach the WebView with its per-entry structure
  unedited: no field renaming, no dropping fields the current UI doesn't use.
  Range-splitting (pagination / active-chain view) is allowed as long as each
  entry stays structurally intact and the full data remains reachable.
- **Consistent naming.** The same action uses the same verb everywhere (method,
  IPC message type, handler). All IPC message `type`s use the `MessageType` enum
  (one source, `webview/src/shared/message-type.ts`, from which the Rust enum is
  generated), never plain string literals.
- **The Host trait is the only way the core touches the environment.** The core
  never calls the windowing system, a dialog or the OS opener itself, and every
  `Host` implementation provides every capability (only genuine no-ops stay
  no-ops).

## Submitting Changes

### Before you start

- For bug fixes, open an issue first (or find an existing one)
- For new features or large changes, **open an issue to discuss** before writing code

### Pull request process

1. Fork the repository and create a branch from `main`
2. Make your changes following the code style and core principles above
3. **Rebase onto the latest `main` before opening the PR.** Always pull the newest
   `main` and rebase your branch on top of it so the PR applies cleanly on the
   current tip — do not open a PR from a stale base.
   ```bash
   git fetch origin
   git rebase origin/main
   ```
4. **Write feature docs for feature PRs.** Any user-facing feature must ship with a
   doc under `docs/features/NNN-feature_name/` (an English `en.md`; feature docs are English only) plus one index line in `docs/features/CLAUDE.md`. See
   [docs/features/CLAUDE.md](docs/features/CLAUDE.md) for the format.
5. **Ensure cross-platform safety.** Any code that can touch the OS must work on
   Windows, macOS, and Linux. **Windows is not a single environment** — treat
   `cmd`, PowerShell, **WSL**, and **WSL2** as distinct shells. Build paths with
   `Path`/`PathBuf` (never a hardcoded `/` or `\`), use `std::env::temp_dir()`
   (not `/tmp`); avoid Unix-only commands (`which`, `chmod`, POSIX pipes) and
   signals (`SIGKILL`) without a `cfg` branch and a test for the other side;
   account for `\r\n` vs `\n`, `HOME` vs `USERPROFILE`, and PATH asymmetry on WSL.
   A project folder or a click must never start a program that was not chosen
   (see [docs/desktop/ARCHITECTURE.md](docs/desktop/ARCHITECTURE.md) §5, rules 6 and 7).
6. **Keep line endings.** A few source files are CRLF in the working tree
   (`git ls-files --eol -co --exclude-standard | grep crlf` lists them); edit them
   without changing their line endings. Shell scripts are LF.
7. Ensure all checks pass (tests cover the layers: WebView / Rust / scripts):
   ```bash
   bash ./scripts/build.sh wv-lint
   bash ./scripts/build.sh wv-test
   bash ./scripts/build.sh desktop-lint
   bash ./scripts/build.sh desktop-test
   bash ./scripts/build.sh script-test   # when scripts/ changed
   bash ./scripts/build.sh desktop-build # when packaging or the updater changed (Windows)
   ```
   CI (`.github/workflows/ci.yml`) runs the lint, test and script-test commands on Ubuntu and Windows for every pull request.
8. Write a clear PR description explaining **what** you changed and **why**
9. Submit the PR against `main`

### What to expect

- We aim to review PRs within a few days
- We may suggest changes — this is collaborative, not adversarial
- Once approved, we will merge your PR

## Questions?

- Open a [GitHub Issue](https://github.com/Birkankader/ai-bridge-desktop/issues) for bugs or feature requests
- Check existing issues for known problems or planned features

Thank you for helping make AI Bridge better!
