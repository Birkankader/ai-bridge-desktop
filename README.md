# AI Bridge

A desktop app for [Claude Code](https://www.anthropic.com/claude-code). It gives the `claude` CLI a graphical interface with the UX of Cursor's Claude Code extension: chat with your codebase, plan changes, review proposed edits before they are applied, and keep sessions, projects and tasks in one place.

Developer and publisher: **Birkan Kader**. Version: **0.13.0**.

AI Bridge is a [Tauri](https://tauri.app) app: a Rust backend and a React interface in one process, drawn by the operating system's web view. It started as a JetBrains plugin and became a standalone desktop app in 0.13; the plugin and browser sources are maintained separately in [Birkankader/ai-bridge](https://github.com/Birkankader/ai-bridge) (the shared plugin baseline is commit `e74c71a`). This private repository contains the complete desktop app and its build tools.

## Features

- A session rail with the current project's chats, a project switcher and several windows.
- Workspaces: a main project plus linked projects in one chat, with review grouped by project.
- A review sheet for proposed edits: step through the files, approve or decline hunks, add line comments.
- Permission prompts inline in the conversation.
- MCP server management, scheduled messages, and automatic continue after a usage limit resets (on by default).
- A task queue with a concurrency limit and a local CPU and memory panel; a low resource mode.
- Search across conversations, bookmarks and decision notes.
- Thinking effort chosen from the model menu (applies to the next message).
- Nine interface languages (English, Türkçe, Deutsch, Español, Français, Português, Русский, فارسی, العربية).

Everything goes through the official `claude` CLI: whatever you can do with `claude ...` in a terminal can be done here, and AI Bridge depends on no Claude SDK library.

## Install (Windows)

1. Download the setup, `ai-bridge-desktop-<version>-windows-<arch>-setup.exe` (`x64` or `arm64`), from `https://birkankader.com/apps/ai-bridge/<version>/`. The current version and the exact address of its setup are in the update feed, [latest.json](https://birkankader.com/apps/ai-bridge/latest.json).
2. Run it. It installs for your user only (no administrator prompt), adds a Start menu entry and an uninstaller, and sets up the WebView2 runtime if your system does not have it.

The installer is not signed with a code-signing certificate yet, so Windows SmartScreen may show a warning. Updates are different: every update archive is signed, and the app verifies the signature against the public key it was built with before it installs anything.

**Updates.** About a quarter of a minute after it starts, the app asks the feed above for the latest version number (a plain web request, no account or identifier). When there is a newer version a banner offers "Install and restart"; nothing is downloaded or installed until you click it. Turn the check off in Settings → About → Updates.

macOS and Linux: there is no installer yet. The code builds and its tests run on both (see CI), so you can [build from source](#build-from-source).

## First run

- Install the Claude Code CLI and sign in to it in a terminal. Check that `claude --version` works. AI Bridge has no account of its own and does not log you in: it runs your installed `claude`, which keeps its own credentials. The CLI path can be set in Settings if `claude` is not on your `PATH`.
- Start AI Bridge, choose a project folder and send a message.
- Settings are kept in `~/.ai-bridge` (and per project in `<project>/.ai-bridge`). On the first start the app copies, once, what an installation of 0.39 or older left in `~/.claude-code-for-acme`: settings, harness conversations, project settings and chat titles. The old files are neither moved nor deleted. Claude's own account and conversation files are used as they are. The terms of the Claude provider apply.
- Diagnostic logs are in `~/.ai-bridge/logs/`; see [logging.md](logging.md).

## Build from source

You need Rust 1.88 (the MSVC toolchain on Windows), Node.js 22.13 or newer, the pnpm version pinned in `packageManager`, and Python 3 for `source-zip` (`python3`, `python` or `py -3`). On Windows run the commands in Git Bash. Run them from the repository root:

```sh
bash ./scripts/build.sh wv-install
bash ./scripts/build.sh wv-lint
bash ./scripts/build.sh wv-test
bash ./scripts/build.sh desktop-lint
bash ./scripts/build.sh desktop-test
bash ./scripts/build.sh desktop-dev      # run the app in development
bash ./scripts/build.sh desktop-build    # build the installer (Windows)
bash ./scripts/build.sh source-zip
```

Build outputs:

| File | Command | Contents |
|---|---|---|
| `dist/ai-bridge-desktop-<version>-windows-<arch>-setup.exe` | `desktop-build` | The Windows installer |
| `dist/ai-bridge-desktop-<version>-windows-<arch>-setup.exe.sig` | `desktop-build` | Its update signature (only when a signing key is set) |
| `dist/ai-bridge-desktop-<version>-source.zip` | `source-zip` | The corresponding source |

`bash ./scripts/build.sh -h` lists every command. A build made without `desktop/src-tauri/tauri.updater.conf.json` has no update feed and never checks for updates. How the project is put together: [docs/desktop/ARCHITECTURE.md](docs/desktop/ARCHITECTURE.md).

## License

GNU AGPL v3. The [license text](LICENSE) and the [source and copyright notices](COMMUNITY_NOTICE.md) are part of the distribution. The corresponding source is published next to the installer as `ai-bridge-desktop-<version>-source.zip` and development is hosted in the private GitHub repository [Birkankader/ai-bridge-desktop](https://github.com/Birkankader/ai-bridge-desktop). The software is provided without warranty.

AI Bridge is an independent fork of [Swttch](https://github.com/Swttch/swttch) v0.30.1 and is not an official Anthropic or Swttch product.

All documentation: [docs/README.md](docs/README.md). To contribute: [CONTRIBUTING.md](CONTRIBUTING.md).
