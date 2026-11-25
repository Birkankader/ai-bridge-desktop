# AI Bridge documentation

Index of everything under `docs/`. For the product overview see the [README](../README.md); to contribute see [CONTRIBUTING.md](../CONTRIBUTING.md) and the agent rules in [CLAUDE.md](../CLAUDE.md) / [AGENTS.md](../AGENTS.md).

## The desktop app (`desktop/`)

AI Bridge is a Tauri desktop app. These documents are its design and the record of what moved over from the JetBrains plugin.

| Document | What it covers |
|---|---|
| [ARCHITECTURE.md](./desktop/ARCHITECTURE.md) | The shape of the app: crates and folders, the IPC transport, the `Host` trait, porting rules, the milestones R0–R6 and what each decided |
| [PARITY.md](./desktop/PARITY.md) | The checklist of every message the Node backend answered and where it landed in Rust, what was dropped with the plugin, and the behaviour that had to survive |
| [Odak design boards](./desktop/design/README.md) | The static mockups of the interface the user chose (rail, chat column, review sheet, workspaces) |
| [TEAM_MEMORY.md](./desktop/TEAM_MEMORY.md) | Memory beyond one chat: the local phases built first (recall by topic, notes linked to files, curation of what a turn taught, search over past chats, words for `search_code`), and the design of a self-hosted team server that shares curated notes and a vector cache, not built |

## For users

| Document | What it covers |
|---|---|
| [Feature guides](./features/CLAUDE.md) | One guide per feature, written for users, in the style of release notes. Most were written while the product was a JetBrains plugin; the IDE-only features (editor context, IDE diff viewer, tool-window modes) were dropped in the desktop app, see [PARITY.md](./desktop/PARITY.md) |
| [Troubleshooting](./troubleshooting/en/README.md) | Known problems and workarounds (en, es, de, fr) |
| [Message queue](./MESSAGE_QUEUE_TR.md) | Sending messages while a task runs (Turkish) |
| [API recovery](./API_RECOVERY_TR.md) | Auto-continue after API errors and the context budget (Turkish) |

## For contributors

| Document | What it covers |
|---|---|
| [docs/CLAUDE.md](./CLAUDE.md) | Writing rules for docs |
| [Principle exceptions](./principle-exceptions/README.md) | Recorded exceptions to the project principles and how to add one |
| [Logging](../logging.md) | Log files (`desktop.log`, `webview.log`), rotation, levels and how to view logs |
| [Releasing](../.claude/skills/deploy/SKILL.md) | `release-desktop`, the update feed and the signing key. The checks before a release are in the [precheck](../.claude/skills/precheck/SKILL.md) skill; the design is in [ARCHITECTURE.md](./desktop/ARCHITECTURE.md) section 9.5 |
| [Build-time environment](../.env.example) | The `.env` files `scripts/build.sh` loads and what they may hold |
| [Improvement report](./IYILESTIRME_RAPORU_TR.md) | October 2026 usability and performance report (Turkish) |
| [img/](./img/) | Screenshots used by the docs |

## Plugin-era records (history)

Kept as written. They describe the JetBrains plugin, which was retired when AI Bridge became a desktop app (the last plugin source is commit `e74c71a`).

| Document | What it covers |
|---|---|
| [Plugin description (English)](./marketplaces/jetbrains/en.md) · [Turkish](./marketplaces/jetbrains/tr.md) | The plugin's description text |
| [IDEA 2023 validation](./VALIDATION-0.34.md) | IDEA 2023 compatibility record |
| [performance/](./performance/) | Benchmark JSON (JCEF) the reports cite |

## Reports (`reports/`) — history

Engineering plans and results from earlier releases, kept as written and never edited — Turkish unless noted — with the product names of their time: Swttch, Claude Code Workspace, AI Bridge.

| Report | Subject |
|---|---|
| [REFACTOR_PLAN_TR.md](./reports/REFACTOR_PLAN_TR.md) | Swttch 0.30.1 performance and community release — plan |
| [REFACTOR_RESULTS_TR.md](./reports/REFACTOR_RESULTS_TR.md) | Swttch Community 0.30.1.1 — results |
| [AI_BRIDGE_PLAN_TR.md](./reports/AI_BRIDGE_PLAN_TR.md) | AI Bridge implementation plan |
| [AI_BRIDGE_RESULTS_TR.md](./reports/AI_BRIDGE_RESULTS_TR.md) | AI Bridge 0.31.0 — results |
| [INDEPENDENCE_PLAN_TR.md](./reports/INDEPENDENCE_PLAN_TR.md) | Independent plugin plan — 0.31.1 |
| [INDEPENDENCE_RESULTS_TR.md](./reports/INDEPENDENCE_RESULTS_TR.md) | Independent distribution — 0.31.1 |
| [RELEASE_0.35_TR.md](./reports/RELEASE_0.35_TR.md) | Claude Code Workspace 0.35 — auto-continue after dropped connections |
| [AI_BRIDGE_0.1_TR.md](./reports/AI_BRIDGE_0.1_TR.md) | AI Bridge 0.1 — move to its own identity |
| [RELEASE_0.1_TR.md](./reports/RELEASE_0.1_TR.md) | AI Bridge 0.1 release notes |
| [EFFORT_VERIFICATION_TR.md](./reports/EFFORT_VERIFICATION_TR.md) | Thinking effort level — 0.1 |
| [AUTO_RESUME_FIX_TR.md](./reports/AUTO_RESUME_FIX_TR.md) | Auto-resume after a usage limit — 0.1 |
| [WINDOWS_STARTUP_TR.md](./reports/WINDOWS_STARTUP_TR.md) | Windows startup investigation — 0.1 |
| [FIRST_SEND_FREEZE_TR.md](./reports/FIRST_SEND_FREEZE_TR.md) | Windows IntelliJ first-message freeze |
| [CONTEXT_PROMPT_FIX_TR.md](./reports/CONTEXT_PROMPT_FIX_TR.md) | Context usage and consecutive messages — 0.1 |
| [CLOSE_CPU_FIX_TR.md](./reports/CLOSE_CPU_FIX_TR.md) | Resource use after closing — 0.1 |
| [PERFORMANCE_RESCAN_TR.md](./reports/PERFORMANCE_RESCAN_TR.md) | Performance and message delivery, second scan — 0.1 |
| [INSPECTION_TRIGGER_FIX_TR.md](./reports/INSPECTION_TRIGGER_FIX_TR.md) | Tab event that restarted Java inspections — 0.1 |
| [HARNESS_AND_FEEDBACK_TR.md](./reports/HARNESS_AND_FEEDBACK_TR.md) | Feedback fixes, OpenCode / DeepSeek harness, computer use |
| [PRD.md](./reports/PRD.md) | Original product requirements (English, from the upstream project) |
| [full.txt](./reports/full.txt) | A captured one-line `class not found: PathManager` error output |
