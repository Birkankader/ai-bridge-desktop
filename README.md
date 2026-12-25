<!-- kader-portfolio:begin -->
<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset=".github/portfolio/cover-dark.svg"><source media="(prefers-color-scheme: light)" srcset=".github/portfolio/cover-light.svg"><img src=".github/portfolio/cover-light.svg" alt="AI Bridge | AI-powered coding environment" width="100%"></picture></p>

A desktop coding workspace with a built-in agent runtime, reviewable edits and optional CLI adapters.

[Portfolio](https://birkankader.com)

<details>
<summary>Product screenshot</summary>

![AI Bridge chat workspace](docs/img/screenshot-chat.png)

</details>

<!-- kader-portfolio:end -->

# AI Bridge

A desktop coding app with a built-in agent and optional adapters for [Claude Code](https://www.anthropic.com/claude-code), OpenCode, DeepSeek and Codex. It gives you Cursor's coding UX: chat with your codebase, plan changes, review proposed edits before they are applied, and keep sessions, projects and tasks in one place.

Developer and publisher: **Birkan Kader**. The current version is the latest of the [releases](https://github.com/Birkankader/ai-bridge-releases/releases).

AI Bridge is a [Tauri](https://tauri.app) app: a Rust backend and a React interface in one process, drawn by the operating system's web view. It started as a JetBrains plugin and became a standalone desktop app in 0.13. This repository contains the complete desktop app and its build tools: the Rust core with the built-in agent runtime and its tools (`desktop/crates`), the Tauri shell (`desktop/src-tauri`) and the React interface (`webview`).

## Features

- **Settings → Appearance** previews each theme. Choose **Custom** to set the background and accent colors.
- A session rail with the chats of every environment, pinned chats on top, and several windows.
- Environments: one project folder, or a main one plus linked ones in one chat, with review grouped by project.
- A review sheet for proposed edits: step through the files, approve or decline hunks, add line comments.
- Permission prompts inline in the conversation.
- A built-in runtime with its own tools, checkpoints, fork, compaction, MCP and subagents; Claude Code, OpenCode, DeepSeek and Codex remain optional adapters.
- Scheduled messages, and automatic continue after a usage limit resets (on by default for Claude Code chats).
- A limit on how many chats work at once, a list of the running and waiting ones with the CPU and memory the app uses, and a low resource mode.
- Search across conversations, bookmarks and decision notes.
- Nine interface languages (English, Türkçe, Deutsch, Español, Français, Português, Русский, فارسی, العربية).

The built-in agent talks directly to an OpenAI Chat Completions-compatible gateway and uses no vendor SDK. If you choose the Claude Code adapter, it runs your installed `claude` CLI, so whatever you can do with `claude ...` in a terminal remains possible there.

## Install (Windows)

1. Download the setup, `ai-bridge-desktop-<version>-windows-<arch>-setup.exe` (`x64` or `arm64`), from the releases at `https://github.com/Birkankader/ai-bridge-releases/releases`. The current version and the exact address of its setup are in the update feed, [latest.json](https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json).
2. Run it. It installs for your user only (no administrator prompt), adds a Start menu entry and an uninstaller, and sets up the WebView2 runtime if your system does not have it.

The installer is not signed with a code-signing certificate yet, so Windows SmartScreen may show a warning. Updates are different: every update archive is signed, and the app verifies the signature against the public key it was built with before it installs anything.

**Updates.** About a quarter of a minute after it starts, the app asks the feed above for the latest version number (a plain web request, no account or identifier). When there is a newer version a banner offers **Install and restart**, and the app also installs it by itself once it has been idle for 15 minutes. With **Install updates automatically** off in Settings → Updates & about, nothing is downloaded or installed until you click. **Check for updates on start** on the same page, under **Advanced**, turns that check off.

macOS and Linux: there is no installer yet. The code builds and its tests run on both (see CI), so you can [build from source](#build-from-source).

## First run

1. Open **Settings → Agents & models → AI Bridge connection**, enter your gateway's exact endpoint, model and API key, and use **Test connection**. The provider profile is global. Its key is kept in Windows Credential Manager; on other systems it is stored privately in `~/.ai-bridge/native-provider.json`.
2. Choose **Chat without a folder** or open a project folder, then send a message. Folderless chats share a working folder named `AI Bridge Chats` in your home directory. New chats use the agent selected in **Settings → Agents & models → Default agent for new chats**; the built-in AI Bridge agent is the recommended choice for a new installation. Existing installations keep their stored agent.
3. Claude Code, OpenCode, DeepSeek and Codex are optional. To use Claude Code, install the `claude` CLI and sign in to it in a terminal, then choose **Claude Code** as the agent. To use Codex, install `codex-acp` (Settings → Agents & models → **Set up another agent**, or `npm install -g @agentclientprotocol/codex-acp`), sign in with `codex login`, then choose **Codex**. AI Bridge has no account of its own and does not log you in; the CLI keeps its own credentials, and the terms of that provider apply.
- Settings are kept in `~/.ai-bridge` (and per project in `<project>/.ai-bridge`).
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
| `dist/ai-bridge-desktop-<version>-source.zip` | `source-zip` | The corresponding source as an archive |

`bash ./scripts/build.sh -h` lists every command. A build made without `desktop/src-tauri/tauri.updater.conf.json` has no update feed and never checks for updates. How the project is put together: [docs/desktop/ARCHITECTURE.md](docs/desktop/ARCHITECTURE.md).

A build can also be made for one organization, with its model gateway, Jira and Bitbucket servers, bug report address and its own agents compiled in from a git-ignored `desktop/organization/` folder. A build without that folder, like the one CI makes, carries none of them, and neither does a published release. See "Organization builds" in [AGENTS.md](AGENTS.md).

## Reporting problems and security issues

Report bugs and ask for features in this repository's [issues](https://github.com/Birkankader/ai-bridge-desktop/issues). Report a security vulnerability privately as described in [SECURITY.md](SECURITY.md), not in a public issue.

## License

GNU AGPL v3. The [license text](LICENSE) and the [source and copyright notices](COMMUNITY_NOTICE.md) are part of the distribution. Development happens in this repository, and `ai-bridge-desktop-<version>-source.txt` next to each installer links to the commit it was built from, its corresponding source. Older releases carry a source zip instead. The software is provided without warranty.

AI Bridge began as a fork of [Swttch](https://github.com/Swttch/swttch) v0.30.1. The React interface started from Swttch's and keeps its notices; the Rust core was written for AI Bridge, partly porting the behaviour of Swttch's Node.js backend, and the built-in agent runtime is new. It is not an official Anthropic or Swttch product.

All documentation: [docs/README.md](docs/README.md). To contribute: [CONTRIBUTING.md](CONTRIBUTING.md).
