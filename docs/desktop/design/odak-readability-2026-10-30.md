# Odak: readable workbench — 30 October 2026

Implementation brief for OpenCode Go / `deepseek-v4.1-flash`. Based on the user's Turkish usability review and current source. The referenced five screenshots were not attached, so their actual zoom/DPI is unverified.
[Design board](odak-readability-2026-10-30.html) shows chat, settings and review with illustrative content.

## Direction and dimensions

Keep Odak's session rail, restrained accent, semantic light/dark themes, streaming conversation and changes bar. These decisions supersede the old boards' 736px column and serif replies. Do not change runtime behavior, permissions, saved preferences or provider data.

| Surface | Target at normal zoom |
| --- | --- |
| Session rail | 264px initially; pointer/keyboard resize within 240–360px; preserve narrow-window drawer |
| Transcript/tools | Fluid, at most 1120px including gutters; prose inside at most 880px |
| Composer/banners | Same broad alignment as transcript; controls wrap rather than clip |
| Settings | 920px including gutters, scope aligned with form; 24–32px gutters |
| Review | 88% desktop sheet, expand/restore to fill window; full width when narrow |
| UI/prose/metadata | 14px / 16px with 1.65 line-height / 12–13px nominal |
| Controls | At least 28px icon hit targets; ordinary buttons 32–36px |

Superseded on 5 November 2026 by feature 140: rail 288px (240–400px), column 880px.

Use installed Instrument Sans/system UI for normal replies and UI, DM Mono/system mono for technical text. Preserve user font-size/density choices; inspect root font application before changing rem proportions. Never force zoom or migrate settings. Semantic palette tokens, readable secondary labels, visible keyboard focus, logical RTL spacing. Check 800/1100/1440px and 125% equivalent zoom.

## Conversation and real progress

Reuse StepGroup, stepSummary, tool status/result maps and NativeToolCard. Title groups by actual tool kinds: Reading files, Searching the project, Editing files, Running commands, or Agent activity for mixed/unknown work. Keep operation count secondary. Do not infer task success from command text or missing results. Full command, cwd, output, path and time remain in details; shorten display only.

Failures, declined operations and waiting states remain visible when collapsed. Never fold permission cards, questions, plans, review actions, errors or substantive assistant text into an innocuous group. Prefer one timestamp per compact group, retain detailed timing inside. Suppress empty completed thinking shells, preserve substantive thinking and one active status. No LLM requests to invent progress summaries.

## Agents and connections

Keep routes and setting keys. Rename Model navigation label to “Agents & connections” / “Ajanlar ve bağlantılar”. Clearly label “Default agent for new chats”; existing chats retain their agent.

Catalog order/groups:
1. Default agent for new chats.
2. AI Bridge connection: endpoint → API key/credential source → model → connection test.
3. AI Bridge model capabilities: context capacity, image input.
4. AI Bridge execution: request budget, command environment.
5. Claude Code models and image compatibility, clearly marked CLI-only.
6. Installed external agents: availability, version, executable.

Favor relevant sections for selected agent; other agents remain discoverable/configurable/searchable without changing the new-chat default. Reuse catalog/search, not a duplicate index. Do not invent vision text conversion or other unsupported runtime behavior. Do not present Claude Default Model as affecting native chats.

Long-value fields (URLs, model IDs, paths, environment names, secrets) are full width below labels; short toggles/numbers/selects remain beside labels. Add one shared SettingRow layout prop if needed, not per-row breakpoints.

Scope tabs align with form. Preserve inherited/project override/global-only mechanisms. Credentials stay global, write-only, never rendered/logged. Windows user environment and “Applies to new sessions” appear near their fields. Keep save-on-blur and immediate select/toggle saves. Reuse SettingSaveStatus/hooks for actual Saving/Saved/Failed promise states. Installed, connection verified and default agent are different states. A connection result must become stale after settings change.

## Composer and sessions

Two wrapping control groups: agent/model identity, then effort/permission behavior. Visible “Effort: Auto” / “Efor: Otomatik”, not bare Auto. Persistent legible warning-colored bypass chip, with text, preserving selected mode and exact behavior. Native fixed model remains a display, not a fake picker. Preserve send/stop/attachments/shortcuts.

Modify actual AppShell/SessionRail, not only older SessionList. Allow two-line titles; existing rename/pin commands usable by keyboard/touch. Preserve custom titles verbatim. Show actual available run/wait/error state; no inference from last-message text.
Semantic automatic titling needs real summarization data: preserve existing title generation, do not strip arbitrary prefixes or add model calls in this UI pass. The immediate correction is readable titles and accessible rename.

## Applied changes review

Keep pending permission proposals distinct from applied, read-only history. Heading: Applied changes; state actual basis (loaded session edits, full recorded before/after, or fragment). Never claim Git/session-start baseline without evidence.
Expansion is local view state; preserve Escape ownership, focus trap/return, file navigation and pending permissions.

Default to net before/after only for a provably continuous full-file applied-edit chain: same file, each prior after equals next before, no missing/pending/failed gap. Otherwise retain per-edit view and explain why aggregate is unavailable. Never concatenate fragments into a guessed file, read today's disk as historical baseline, or erase failed/declined history. Keep individual history available alongside valid net view.

Wrap toggle for long lines; existing renderer's word-level highlighting where supported. Markdown final-document preview only with full recorded resulting text, via existing sanitized Markdown component. Unknown/partial content remains explicitly unavailable.

## Existing code and checks

| Area | Entry points |
| --- | --- |
| Layout | index.css, styles/workbench.css, tailwind.config.js, ChatPage/index.tsx, font/density application/theme tests |
| Rail | components/AppShell/{SessionRail,RailSessionRow,railState,AppShell}, AppShell tests |
| Activity | ChatPage/{StepGroup,groupStepRuns,ChatMessageArea,ThinkingStreamingMessage}, message-renderers/{stepSummary,NativeToolCard,AssistantMessageRenderer}; step/native/streaming tests |
| Settings | SettingsLayout, ScopeTabs, catalog, CategoryPage, common row/save components, Model/*, Harnesses/*, UserEnvironment/*; search/scope/save/provider tests |
| Composer | ChatInput/{index,Tag,EffortChip,InputModeTag,ModelTag,composerLabels}; effort/permission tests |
| Review | ReviewSheet/{ReviewSheetFrame,SheetParts,ReadOnlyPane,DiffCards,editRecords,reviewSheet.css}; review/diff/status/keyboard tests |
| Text | Existing locale catalogs: meaningful English/Turkish and key parity everywhere, no raw new English JSX |

Frontend presentation/local state only. Preserve IPC, raw provider events, Host architecture, credentials and unrelated dirty work. No new dependencies, backend feature, commit, push, installer or deployment. Compare implementation against supplied dirty-tree baseline, not HEAD.

## Delivery order and acceptance

1. Widths/type/rail/composer and focused tests.
2. Activity summaries, error/wait visibility, thinking. Regressions: missing result, failure, mixed group, permission waiting, full raw details accessible.
3. Settings grouping/long inputs/scope/save. Regressions: search, native vs Claude, save errors, stale connection result.
4. Review expansion/wrap/safe aggregate/Markdown. Regressions: chain gaps, incomplete baseline, failed/declined history, read-only, Escape/focus return.
5. Explicit Git Bash: `bash ./scripts/build.sh wv-lint`, `wv-test`, `wv-build`. Record exits/counts; independently inspect incremental diff.

Use fixtures for visual checks. A browser mock does not prove Tauri IPC or Windows DPI behavior. Report verified sizes/runtime paths and any justified deferred item. A design board alone is not implementation.

## Implementation and verification

Implemented with OpenCode Go `deepseek-v4.1-flash`, then independently reviewed and integrated into the working tree. The review corrections cover genuine tool statuses, linear group summaries, missing edit records, stale connection tests (including key rotation and StrictMode), and out-of-order save responses. Existing concurrent native-runtime work was preserved.

Final checks in the main checkout on 30 October 2026:

| Command | Result |
| --- | --- |
| `bash ./scripts/build.sh wv-lint` | Passed: TypeScript and ESLint, exit 0 |
| `bash ./scripts/build.sh wv-test --maxWorkers=4` | 4,734 passed; 11 benchmark tests skipped; 0 failed; exit 0 |
| `bash ./scripts/build.sh wv-build` | Passed, exit 0; Vite reports large output chunks |
| `git -c core.whitespace=cr-at-eol diff --check` | Passed, exit 0 |

The HTML design board was visually checked at 800px and 1440px; the live Tauri app and Windows DPI were not checked. The user's font-size preference and existing automatic chat titling remain unchanged. Net review requires complete recorded before/after text; partial CLI edits keep their individual history. No installer, commit or push was produced.

### Phase 2: the chat screen with the built-in agent

A reviewer ran the real app against a scripted gateway and listed what the chat screen still did not show. This phase answers that list for native chats. It is presentation and local state only: `provider.raw`, the native journals, the tool arguments, the saved preferences and every Claude Code / CLI path are untouched.

What now holds:

- **Grouped tool work.** Native calls are compact steps, so `groupStepRuns` folds consecutive ones into the existing `StepGroup`, titled from real tool kinds (`read_file` and `list_files` → reading, `search_files`/`git_*` → searching, the two together → exploring, `edit_file`/`write_file` → editing, `run_command` → commands, anything else mixed → agent activity). The card opens by itself while running, failed or declined, and a run of one step is not a card at all: it is drawn as the step's own row, so the only call is not hidden behind "Editing files · 1 step". `update_plan` is not a row: its plan is drawn as the plan, and its event stays in the journal.
- **Row chrome.** `entryRuns` marks an entry that continues a same-author, same-minute run; `EntryFrame` then leaves its gutter empty. A step group already draws one frame. The bookmark icon is hidden until hover or keyboard focus and stays visible on an entry this window knows is bookmarked (`rememberBookmark`), so no request is made per row.
- **Plain words and project paths.** `describeNativeToolStep` speaks *Read src/math.js*, *Search for add*, *List .*, *Edit src/math.js*, *Run node test.js*, and MCP as *server › tool*, with the verb following the call's status: *Editing …* while it runs, *Edited …* once it did, *Edit …* when it failed or was declined. Paths are project-relative, with the absolute path as the tooltip and in the details. `NativeToolCard` and `ToolStep` share one row (`StepLine`), so Claude and native steps read alike (Claude rows keep their existing tenses).
- **Plan.** Real status icons with screen-reader names in the transcript column; a compact *Plan 1/3 · next step* line above the composer opens the list and disappears when the plan is finished.
- **Permission card.** The card is bounded by the available height, its middle scrolls, and its answers and *Esc to cancel* stay visible. A command's meta line is one quiet line — the shell's name (*PowerShell*), the working directory relative to the project (left out at the project's root, `~`-style under the home directory) and `2 min` — with the executable, the whole directory and the milliseconds under *Technical details*. The sandbox is one expandable line whose words come from `native/sandbox.rs`, and `\\?\` is stripped for display. The durable command answer is named *Allow this exact command for this chat*, which is the grant `policy::command_grant_key` actually holds (shell, cwd, command, timeout, environment and sandbox scope, for this session).
- **Agent naming.** Mode descriptions, the permission feedback and plan-approval placeholders, the file-changed notice, the recovery hint and the empty state name the running agent (`agentName(harness)`); `INPUT_MODES` descriptions became agent-neutral fallbacks.
- **Welcome and composer.** The welcome text follows `capabilities.attachments`; the setup action is the accent button when no provider is configured; composer labels moved into the `chat` catalog in all nine locales; an unswitchable model chip is a `<span>` whose tooltip names the AI Bridge connection.
- **Panels.** The `/` panel positions itself with classes at the composer's width and gets the app scrollbar for its own scroll box. An empty `@` query now lists top-level files beside the directories (`rank_files`, with tests), so a root `test.js` is reachable. The linked-projects note requires a workspace with linked projects.
- **Keyboard.** `Ctrl+P` and `Ctrl+Shift+P` go through `composerPanelRequest`; the binding first leaves settings, does nothing while a layer is open (`topLayerDepth`), and the composer consumes the request on mount or on the event.
- **Developer data.** The raw event records are a dialog in the conversation tools. Compact context and file checkpoints lead with plain words and collapse the technical values; checkpoints show a local date, plural counts, one text size for their three opening lines, no "recorded" for a normal turn, the child-checkpoint note only in a chat that has children, a project-relative file path (the whole path is the tooltip) with the encoding only when it is not UTF-8, and a confirmed, explained restore whose command count is plural. The review sheet drops the empty *Individual edits* heading, keeps one close control, and draws a single applied edit once — the net change, with the edit's tool and status on one line under it — instead of under both "Net change" and "Edit 1 of 1"; it opens the file through `getAdapter().openFile`.

### Final checks

The table below records the runs made on 30 October 2026, before the phase 2 corrections. The corrections changed code and tests again and were **not** re-run in that session (its rules allowed only `wv-tsc`, which passed):

| Command | Result |
| --- | --- |
| `wv-lint` | Passed: `tsc --noEmit` and ESLint with `--max-warnings 0`, exit 0 |
| `wv-test --maxWorkers=4` | 4,771 passed, 11 skipped, 0 failed, exit 0 |
| `wv-build` | Passed, exit 0 (Vite reports the same large chunks as before) |
| `desktop-test` (full) | Passed, exit 0: 2,846 tests in `ai-bridge-core` plus every integration and app suite, 0 failed (3 ignored) |
| `desktop-lint` | Passed: `cargo fmt --check` and clippy with `-D warnings`, exit 0 |

Not verified: the live Tauri app, Windows DPI scaling and a real model gateway. The CRLF working-tree files were changed through targeted edits, so their diffs are edits rather than whole-file rewrites.

Tests changed because the behaviour they pinned was deliberately changed: the empty `@` query no longer returns directories only (`rank`, `handlers::files`); the native tool card is a compact line (its test was rewritten); the plan notice moved to the transcript column with real icons; the sandbox policy is collapsed behind one line; the permission MCP title uses `›`; the compact-context numbers are plain words behind *Technical details* instead of a disabled preview button; checkpoint restore asks before writing; the composer's commands button is named *Commands and settings*; the harness `@` note needs a real linked project; `INPUT_MODES` fallbacks no longer say Claude.

### Phase 2 corrections

A second review of the real app listed what was still wrong on that screen; each item is fixed for native chats without touching the Claude Code paths:

- **Step rows tell the truth about status.** `nativeStepSentence` picks the sentence's form from the call's status: continuous while running or waiting (*Editing src/math.js*, *Running node test.js*, *Reading …*, *Searching for …*, *Listing …*), past once finished (*Edited*, *Ran*, *Read*, *Searched for*, *Listed*), and the base form with the status label beside it when it failed or was declined (*Edit src/math.js*, status *Failed*). Every locale has the three forms for read, edit, write, run, search, list, git, MCP and the generic tool.
- **A run of one step is not a group.** `groupStepRuns` returns a lone step as an ordinary message row, so no card and no "1 step" count wrap the only call, and its details still open on click. The gutter of such a row says who did it, not "1 step".
- **Reading, listing and searching are one kind of work.** `list_files` counts as reading; a run of reading and searching (or exploring) is *Exploring the project*, and *Agent activity* is left for runs that mix in edits, commands or other tools. Failures, declines, waiting steps, permission cards, questions, plans and prose are still never folded.
- **The command meta line is short.** It reads *PowerShell · src/app · 2 min*: the shell's name rather than its executable path, the working directory relative to the project (left out at the project root, `~`-style under the home directory, shortened outside both) and the timeout in minutes or seconds. The executable, the whole directory and the milliseconds stay under *Technical details*; the approved bytes and scope are unchanged.
- **A single edit is drawn once.** With exactly one applied edit, the review shows the net change and one line under it with the edit's tool and status, instead of the same diff again under *Edit 1 of 1*. Two or more edits keep their per-edit history.
- **File checkpoints speak plainly.** The child-checkpoint paragraph appears only in a chat that really has delegated children; "including later native edits" became "including later edits by the agent"; a normal turn has no trailing "recorded" (an unusual state says *Needs attention*); the three opening lines share one text size; the approved-command line is plural through i18n; "Only files the agent edited are restored" replaces the tool-name sentence; and a file in the restore preview is named relative to the project, with the whole path as its tooltip and the encoding only when it is not UTF-8.
- **The remaining Claude wording names the running agent.** The plan-approval placeholder, the file-changed notice, the output-limit recovery hint and the permission feedback take `{{agent}}`, so Claude Code chats still read Claude and native chats read AI Bridge.

Regression tests were added or updated for every item; as stated above, they were not run in that session.

