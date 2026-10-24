# AI Bridge documentation

Index of everything under `docs/`. For the product overview see the Turkish [README](../README.md); to contribute see [CONTRIBUTING.md](../CONTRIBUTING.md) and the agent rules in [CLAUDE.md](../CLAUDE.md) / [AGENTS.md](../AGENTS.md).

## For users

| Document | What it covers |
|---|---|
| [Feature guides](./features/CLAUDE.md) | One guide per feature, written for users, in the style of release notes |
| [Troubleshooting](./troubleshooting/en/README.md) | Known problems and workarounds (en, es, de, fr) |
| [Marketplace description (English)](./marketplaces/jetbrains/en.md) · [Turkish](./marketplaces/jetbrains/tr.md) | The plugin description. `en.md` is rendered into the plugin descriptor at build time |
| [Message queue](./MESSAGE_QUEUE_TR.md) | Sending messages while a task runs (Turkish) |
| [API recovery](./API_RECOVERY_TR.md) | Auto-continue after API errors and the context budget (Turkish) |

## For contributors

| Document | What it covers |
|---|---|
| [docs/CLAUDE.md](./CLAUDE.md) | Writing rules for docs |
| [Principle exceptions](./principle-exceptions/README.md) | Recorded exceptions to the project principles and how to add one |
| [Build-time environment injection](./build-env-injection.md) | How `.env` values reach the backend and WebView bundles |
| [Logging](../logging.md) | Log files, rotation and how to view logs |
| [Releasing](../distribution/README_TR.md) | Releasing through the update repository (Turkish) |
| [`ai-bridge` launcher](../cli/README.md) | The standalone terminal launcher |
| [IDEA 2023 validation](./VALIDATION-0.34.md) | IDEA 2023 compatibility record |
| [Improvement report](./IYILESTIRME_RAPORU_TR.md) | October 2026 usability and performance report (Turkish) |
| [performance/](./performance/) | Benchmark JSON the reports cite |
| [img/](./img/) | Screenshots used by the docs |

## Reports (`reports/`)

Engineering plans and results from earlier releases, kept as written — Turkish unless noted — with the product names of their time: Swttch, Claude Code Workspace, AI Bridge.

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
