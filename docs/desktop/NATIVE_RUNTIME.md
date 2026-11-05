# Built-in AI Bridge runtime

On 2026-10-28 the user chose a built-in Rust agent harness so AI Bridge can work with a company model gateway and API key without installing an external agent. Claude Code, OpenCode and DeepSeek remain optional adapters. This decision supersedes the earlier product rule that every conversation must run the Claude CLI. CLI equivalence still applies to those CLI adapters; it does not make an external CLI a prerequisite for the built-in runtime.

The native runtime runs in `ai-bridge-core::native`. `engine::resolve_session` fixes a conversation to its recorded runtime and dispatches before `ensure_claude_process`. The used `Engine` facade routes turn delivery, stop, permission decisions, model/mode changes and session shutdown to native or existing `ChatDriver` behavior. CLI process preparation and its stream lifecycle remain in `ChatDriver`; native owns its in-process loop. Both use the existing task limiter and live-session registry. The native supervised handle has no PID, interrupts HTTP and permissions, and cancels supervised tool processes. Backend capabilities are exposed through `GET_ENGINE_CAPABILITIES` and the native model catalog; a native chat keeps its own profile and model (see [Model profiles](#model-profiles-per-chat-models-and-the-messages-protocol--2026-10-31)). The Host remains the only core/environment adapter. No SDK or undocumented agent protocol is introduced.

## First delivery

| Capability | Scope |
|---|---|
| Model connection | Two explicit protocols — `openai_chat_completions` and `anthropic_messages` — with an exact endpoint URL and arbitrary model ID; streaming SSE and usage |
| Configuration | Global-only named profiles (endpoint, protocol, model, budgets, capability) with one active profile; write-only stored key or named environment variable; separate `native-provider.json`, never a normal settings snapshot; the active profile is what a new chat starts from |
| Coding | Rust file listing/read/search through an `.gitignore`-aware walker with glob and regex filters; read-only Git status/diff/log; proposed `edit_file`/`write_file` with exact snapshot, approval and stale-base rejection; approved shell commands |
| Safety and stop | Serial tool calls within each context; plan mode allows only reads and approved web research; approval binds session/run/request/tool; durable intent before mutation; no automatic replay or retry of mutations |
| History | Separate native journal, session rail listing, full reload/resume, rename/delete, workspace mapping; complete raw provider frames retained |
| Existing adapters | Claude, OpenCode and DeepSeek histories/settings retain their formats and chosen runtimes |

Commands display their resolved shell, command and cwd before approval. On Windows an approved shell command runs in a fresh AppContainer with no network capabilities inside a mandatory kill-on-close job: the network is denied, read/write is limited to the approved canonical workspace roots, and only the executable and library roots of installed toolchains named in the approval are read/executable. The DACL is written through handles that ask only for rights outside the Windows share-mode check (`READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE`), so a directory another process holds as its working directory — a terminal shell, a running `start_process`, an editor — does not block the grant or the cleanup with `os error 32`; the DACL itself is written with `SetKernelObjectSecurity`, which replaces exactly that one object's descriptor and never propagates an inheritable ACE to existing children (the access mask alone does not: under `SetSecurityInfo` an existing child was stamped). Windows' own AppContainer-readable system resources stay readable and the container has private profile storage, so this is not a virtual machine or absolute isolation. On other platforms the command is not filesystem- or network-sandboxed and the preview says so. A command whose sandbox cannot be established does not start, and there is no unsandboxed fallback. The global `commandSandbox` setting (Settings › Permissions › Command sandbox, read from `~/.ai-bridge/settings.js` only and never from a project) decides whether that sandbox is used. Since 2026-11-03 it is off by default, by the user's decision: a missing value means off, `true` turns it on, and a value that is not a boolean, a file that cannot be parsed or no file at all keeps it on. Off, commands run as on other platforms, with the user's own file and network access, still under the kill-on-close job and still behind their approval, and the preview, the tool texts and the prompt say so. Their stdout/stderr are saved locally; bounded model previews explicitly identify truncation and support reading the saved output. Native file tools enforce canonical workspace roots, reject traversal/reparse/device paths and preserve supported encoding/newlines.

Production endpoints require HTTPS with system trust; loopback HTTP exists for deterministic mock tests. Redirects, URL credentials, query strings and fragments are refused. Transport errors exclude URLs and credentials. Provider requests have connection/read and response/frame size limits. Credentials are never inserted into tool subprocess environments. Windows stores the profile beneath the current user's data directory and inherits its ACL; Unix creation uses mode 0600.

## Event and persistence contract

`ENGINE_EVENT` is distinct from unchanged `CLI_EVENT`. Its versioned envelope contains `runtimeId`, `sessionId`, `runId`, session-monotonic `seq`, timestamp, an owned `event`, and optional `provider` metadata. `provider.raw` retains the parsed provider JSON object, including unknown fields. Provider frames are never disguised as Claude output. App-owned provider-message and tool-intent records support reconstruction and crash reconciliation.

`~/.ai-bridge/native-sessions/<canonical-project-hash>/<validated-session-id>/` contains metadata, an append-only `journal.jsonl`, optional title, saved tool output, a small `index.json` cache and, for a long chat, a `journal-pages.json` cache. Appends are synchronized and flushed before permission/action transitions. Unfinished tool calls are excluded from reconstructed provider context unless all results match. An interruption instructs the next turn to inspect the workspace; execution never automatically repeats an uncertain edit or command. A malformed/torn journal is preserved and cannot be silently resumed or overwritten. The one repair is for what an older release did: a journal whose only fault is records that reused a `seq` is repaired when it is opened for writing (`store.rs::parse_journal`, under the writer hold). Those records are left out, never renumbered, because compaction records point at `seq`s and prefix digests, and only when everything else then validates; the old bytes are kept as `journal.before-repair-<16 hex of their SHA-256>.jsonl`, the page index is dropped, and a `journal_repaired` record (`leftOut`, `keptAs`) tells the chat. A read never writes, and a journal with any other fault is refused untouched.

`index.json` caches only the fields the session list needs: the title derived from the first user turn, creation/last timestamps and the message count. The journal remains authoritative; the cache is accepted only when its recorded byte length and the SHA-256 of the last up-to-256 journal bytes match exactly. Any append, truncation or rewritten tail invalidates it. `GET_SESSIONS` still reads `metadata.json` (task ownership) and `title.txt` live, so a rename or an owned child is never stale. A missing, unreadable or stale index falls back to reading the journal exactly as before and rebuilds the cache from the same bytes; it never hides, reorders or silently empties a chat. An unreadable/torn journal is still listed with `historyError` and no cache is written for it. Turn bodies, provider frames and tool results are never indexed.

Opening a chat reads its newest whole turns, not its whole journal: `Store::read_page` (`native/store/pages.rs`) sends about 1 MiB of records, at least the last turn whatever its size, cut only where a `turn_started` is so a page projects on its own, and `hasMore`/`oldestUuid` (the `seq` of its first record, as text) let `LOAD_OLDER_MESSAGES` page back until every record has been sent once. No record is edited. With pagination off (`NO_PAGINATION_LIMIT`) the complete journal is sent as one read. `journal-pages.json` next to the journal holds the offset of each `turn_started` and of the few records the client still folds from; it is rebuildable, accepted only while the bytes it was built from are unchanged (their length and last up-to-256 bytes), and only lines added since are read, so only the first read of a long journal goes through all of it. A journal of at most one page has no such file and is read and validated whole; a longer one is validated when `Store::read` or `Store::open` reads it for a turn, because `context::validate` needs the whole chain. Between turns a closed `Journal` leaves its records, its byte tail, its index and its incremental compaction digest (`context::Digested`) to its `Store` (at most four chats, `KEPT_CHATS`); the next `Store::open` of that chat takes them while the file's length, modification and creation times are those the handle left and nothing is set aside next to it, and `read_delegation` answers from them under the same check. Only `std::fs::metadata` is asked: on Windows, opening a file that was just written to for reading waits while the virus scanner reads it again, which grew with the chat and dominated a long chat's turn. A file another process changed fails the check and is read and validated as before. `context::validate_digested` feeds the prefix digest only with records it has not seen, and a compaction whose start, commit and prefix digest it already verified in this process is not replanned (`VERIFIED`, bounded), so validation at every model request no longer replays every summary of the chat. The `JournalWatch` of a turn holds its journal weakly, so the handle closes with the turn. What the chat shows now but folds from older records comes in `earlierEngineEvents` of the first page, whole and unedited: the current goal, the plan, the safety notices and the first and newest group record of each delegating run, which go in front of the page in journal order. An older page is merged by records, not rows: everything the window holds is projected again in journal order, so there is one row per id and the result is what one pass over those records makes, also during a live turn. The Changes bar and the review sheet describe the loaded turns only, as they do for a paged Claude chat. `GET_NATIVE_TASKS`, `GET_CHILD_SESSIONS` and `LOAD_PROMPT_HISTORY` read only their own records through the same file. Other features still read the complete journal when asked (running a turn, compaction, checkpoints, fork, a task's details). Native conversation text is searched by the bounded journal scan described below. Native history is not represented as searchable Claude JSONL. Image input follows a switch in the provider profile and is described below. Compatibility is established only against deterministic local HTTP/SSE fixtures, not the office gateway, GLM deployment or every OpenAI-compatible service.

## Roadmap

One-level native delegation, retained child worktree isolation, non-destructive native conversation forks, regenerating or editing the last turn (an append-only withdrawal), explicit retained-worktree cleanup, the session-list history cache, native MCP `resources/list`/`resources/read`, user-invoked MCP prompts, OAuth sign-in for HTTP/SSE MCP servers, stdio MCP sampling, exact-approval Git writes, public web fetch, explicit task-result apply, review revert, native journal search and text-file attachments are delivered below. Nested delegation, arbitrary team messaging, manual launch/retry, detached jobs, automatic merge, destructive in-place conversation truncation, combined native fork-plus-file-restore, exact shell file-effect snapshots/restore outside a Git work tree (inside one, per-turn workspace snapshots are delivered with the checkpoints), turn-text/full-text indexing, HTTP/SSE server-initiated requests, sampling context export, elicitation/tasks and resource subscriptions/templates remain deferred. Automatic compaction triggered by a provider context-window refusal is delivered below.

## File checkpoints

Native `edit_file` and `write_file` retain the exact approved before and after bytes in `checkpoints/blobs/<sha256>.bin`, with durable receipts in `checkpoints/mutations/<uuid>.json` under the existing native session directory. This includes preexisting dirty bytes, UTF-8/BOM/UTF-16 text and mixed line endings; absent and empty files differ. What an MCP server does beyond these folders is outside checkpoint coverage. An approved command can create, modify, move or delete files anywhere its process can reach, including ignored directories and paths outside the workspace roots, so no ledger entry exists for those effects; what can be recovered of them comes from the workspace snapshots below. The ledger takes no baseline from Git.

### Workspace snapshots of a turn

A root turn that is not in plan mode takes a snapshot of each workspace root when it starts and when it ends (`checkpoints/workspace.rs`), so that a restore can also undo what `run_command`, `start_process` and MCP tools did to files. Only a root inside a Git work tree is covered, where this is safe and cheap; any other root is recorded as `not_git` and the preview says so. A child's turn takes none: its work is in its own worktree, and its parent applies it or does not.

- **What is taken.** `git ls-files --cached --others --exclude-standard` lists the files against the user's own index, read only. Each file is hashed byte for byte (`hash-object -w --no-filters`, so no clean filter or line-ending rule runs) into an object store private to the chat (`checkpoints/workspace/<root id>/objects`, `GIT_OBJECT_DIRECTORY`, with the repository's objects as an alternate), and `update-index --index-info` plus `write-tree` make a tree from a private index (`GIT_INDEX_FILE`). The user's index, refs, stash and hooks are never touched, and nothing is ever written to the repository. A stat cache keeps a turn's second snapshot from hashing unchanged files again. The record is `checkpoints/snapshots/<uuid>.json`.
- **What is left out, by name.** Ignored files; an untracked file over 2 MiB and a tracked one over 64 MiB; links; nested repositories; names it cannot carry; files that cannot be read. Skipped files are named in the record and in the preview, up to 2,000, with the total. The user's global ignore file is not read, as for every `SafeGit` process, so a file ignored only there counts as untracked.
- **Bounds.** Each root has ten seconds, and a folder of more than 300,000 files gives up at once; a snapshot out of time gives up with a note and the turn goes on, and after three of those in a row the root is `too_slow` and that chat stops trying. Hashing progress survives, so a large first snapshot converges over a few turns. Any failure, including a panic, is a note in the record: **a snapshot never fails a turn**. Stop does not wait for the start snapshot: `run_loop` races it against `provider::cancelled`, dropping it kills its Git processes, and a turn stopped then has changed nothing, so it has no end snapshot either. The end snapshot of a turn stopped later still runs, within the same bound.
- **Disk.** Snapshots live and die with the chat's checkpoint data. A chat keeps its last 32 runs once it goes over 40, or halves them when its store passes 512 MiB, oldest first; the journal records this as `workspace_snapshot_pruned` with the runs and the reason. A preview that reaches back past a pruned run states that a later turn is not covered.
- **Restore.** `preview_workspace` compares the turn's before-tree with the current files and adds the differences to the same preview as the ledger's files, under the same rule: a preview first, an opaque token, an explicit confirm. A file that changed after the turn's end, or between two turns' snapshots, is a conflict, and a conflict rejects the whole preview, as it does for the ledger. A file the snapshot did not see created by the turn is never deleted: a file that seems new but sits under changed ignore rules, was on a skip list or is older than the turn is left in place and listed under `left`. Bytes a restore writes are copied to `checkpoints/blobs` first, so the restore record stands alone, and objects borrowed from the repository that its `gc` removed become a conflict that says so. Where the ledger covers a file it wins, unless its own chain is broken, when the snapshot takes over.
- **What the preview states.** Per root: covered or not and why, skipped files with reasons, files left in place with reasons, and that ignored and oversized files, effects outside the folders, running processes, databases and external services are not restored. `commandChangesExcluded` is true only when no root has a usable snapshot of the turn.

The checkpoint surface makes that limit precise instead of implicit. Each recorded turn row carries `commandCount`, and the restore preview carries the ordered list of approved `run_command` calls with their recorded outcome (`success`, `error` or `unknown`) plus `commandInspectionRequired`. The preview states, above the file diffs, what the workspace snapshots can restore of those commands' effects and what they cannot, and without a snapshot, that only `edit_file`/`write_file` changes are restorable; an unknown command outcome adds an inspect-first warning. The `run_command` tool description and the child task seed say the same. Command accounting is read-only evidence derived from `tool_intent`/`tool_result` records; it never authorizes a restore, widens file access or replays a command. A turn that only ran commands has a restore row only when its snapshots saw files change.

The five native checkpoint IPC operations list recorded turns, preview files, restore an opaque preview, cancel a restore and resolve an unfinished restore. Preview tokens expire after five minutes and bind session, canonical roots, journal sequence, ledger generation and exact current file identity/signature/content. An intervening external edit between native mutations breaks continuity even when a later native edit leaves apparently matching bytes. Conflicts reject the entire preview. Restoring a created file only deletes that expected regular file.

Restores stage all target bytes and preserve originals before the first workspace write, recording progress in `checkpoints/restores/<previewId>.json`. Tool edits and restores use the same path locks, ancestor validation, flushed sibling staging and atomic replacement/create-only installation. The shared native operation gate allows ordinary concurrent chats but excludes restores from every overlapping native root, queued dispatch and deletion; the updater waits for restore/recovery handlers. Cancellation rolls back verified installed states. A conflicting rollback leaves backups and `recovery_required`, blocks overlapping native work and offers verified undo or explicit keep-current acknowledgment. Restart reconciliation never replays a tool or automatically continues an unfinished restore. Snapshot and manifest corruption fail closed; snapshot retention cleanup is deferred.

`checkpoint_recorded`, `checkpoint_restore_started` and `checkpoint_restore_finished` are app-owned engine events. Complete original journals and provider JSON remain present. A durable finished restore notice also enters the next provider request as a system message instructing inspection before further action. A committed restore whose notice was interrupted gets that notice exactly once at guarded reconciliation.

## Native conversation fork

Every recorded native user send offers **Fork conversation** in its per-send menu. Forking creates a new root native session whose journal is an exact, validated prefix of the source ending just before that send; the send is retyped on the branch and the source chat is never modified, truncated or deleted. This is the supported "rewind the conversation" behavior: the original suffix stays in the source chat. For the last turn only, see [Regenerating the last reply](#regenerating-the-last-reply--2026-11-05).

`FORK_NATIVE_SESSION {sessionId, messageId, workingDir}` resolves the fork point in the core. Copied records keep `seq`, `runId`, `timestamp`, every event field and the complete provider original; only the app-owned envelope `sessionId` changes. The branch is written to a hidden temporary directory, flushed, re-validated by the journal validator and then renamed into place, so an interrupted fork never appears in the chat list. `metadata.json` keeps an immutable `fork` record naming the source session, the cut sequence, the copied record count and a hash of the source journal lines. The title is copied, the workspace mapping is copied, and `SESSIONS_UPDATED` announces the branch. A source session with a queued/running turn, a compaction or a restore refuses the fork through the existing native operation gate.

App-owned saved-output links (`outputPath`) are relocated to byte-identical copies inside the branch's own `output/` directory, so paged tool output keeps working even if the source chat is later deleted. Provider frames are never rewritten. Missing, non-regular, escaping or oversized saved outputs fail the fork before anything is published. Exception: when the copied prefix keeps a committed compaction record, those links are left exactly as recorded and no output files are copied, because the summary's recorded source hash covers the serialized tool results; their pages stay readable while the source chat exists.

`delegation_*` records are not copied: the journal validator ties them to the owning session and cross-checks task receipts, so they cannot become a different session's claim. The transcript keeps the ordinary turns around them, including the assistant messages that followed; delegated-task bookkeeping and child authority stay with the source chat. When such records are excluded, compaction records in the prefix are excluded too, because a summary hash may cover them; the branch is then a valid un-summarized transcript and can be compacted again. A prefix without delegated-task records keeps its compaction records.

The branch's checkpoint ledger starts empty: inherited turns are history and cannot be rewound to in the branch. File restore stays the per-send **Restore files to here** flow on the source chat. **Undo this turn** composes the two from the webview: the restore's own preview and confirmation first, then this fork, only if the restore finished as `completed` (a turn with nothing to restore confirms and forks). There is no one receipt covering both steps: neither edits the source journal, so an interruption between them leaves the files restored and the source chat whole, and the toast says to fork by hand. As above, the branch's ledger starts empty, and the effects of commands are not reverted, which the preview states.

These are verified whole-file writes, not a multi-file filesystem transaction. Native writers share exclusion and recheck exact state immediately before each rename/removal, but portable filesystem APIs cannot compare-and-swap against an unrelated process writing in the final check-to-install interval.

## Manual context compaction

Native conversations expose **Compact context** in conversation actions and the command palette. A local preview explains the older-turn summary, retained turns and exact serialized context bytes. Starting makes a model request using the configured exact protocol, endpoint and model, in the form described under "Prompt caching"; it consumes one global task slot. Closing the dialog leaves the operation available for inspection or cancellation. Its status, summary and before/after bytes survive reload. This manual path has no tokenizer and no invented model catalogue. Automatic summaries and where the context window comes from are described below.

The four app-owned IPC operations get state, preview, start and cancel an exact compaction ID. Five-minute previews bind the canonical workspace/linked roots, journal head/hash, prior summary and public provider selection. Busy conversations and stale previews are refused. Repeated accepted IDs return the same operation, including after restart; interrupted operations never automatically retry. Same-session send admission and synchronous enqueue share the checkpoint gate. The reservation excludes overlapping restore/deletion while allowing other ordinary conversations within the global budget. Queued cancellation, stop, session deletion and update drain retain the reservation through cleanup; compaction never emits chat turn or stream lifecycle events.

The shared validated context builder retains the latest two complete turns and the suffix from any earlier unresolved tool call, permission, intent or incomplete turn. Exchanges enter provider context only when call/result IDs match one-to-one. Resolved failed or cancelled turns may become eligible: their exact outcomes and denied permission decisions are explicitly included in summary source data, while original ledger records remain unchanged. This avoids making one old, fully resolved failure permanently block later compaction. Unresolved outcomes continue to require inspection and are never replayed.

One flushed `compaction_committed` append activates a summary. It names the prior summary, advances a closed-turn cut and hashes deterministic recorded source data, outcome references and original safety-notice references. Hash validation does not depend on current tool definitions or the base system prompt, which may evolve across app upgrades. A successor summarizes its predecessor plus newly eligible context; it does not resend all compacted original history or stack multiple active summaries. Future requests retain base system instructions, one explicitly labelled assistant historical summary and the original retained message projection. Every restore/recovery notice remains authoritative outside the lossy summary. Full transcript delivery and all original provider JSON, tool output, permissions and checkpoints remain accessible.

Only a nonempty clean `stop` response without tools and at most 64 KiB UTF-8 can commit. The complete next-chat request context, including the summary wrapper, retained notices and actual tools, must serialize to fewer UTF-8 bytes than before. Empty, malformed, truncated, tool-bearing, oversized and nonreducing responses fail without activation. Cancellation observed before the append wins; after the append, late cancellation returns completed. Provider frames and usage preserve full original JSON and identify their app-owned request/purpose separately from the provider request ID. Summary deltas do not become assistant answers.

Context accounting measures exact serialization of `{messages, tools?}`, using the ordinary request serializer. Provider token counts are attributed to their particular request, purpose and model; missing or malformed counts remain unknown. Bytes are not tokens, savings do not imply token savings, and the context limit remains unknown.

Network failure, rejected output and cancellation leave the previous context usable. Journal writes synchronize each append, but this is not a disk transaction: an I/O failure or power loss can leave a torn journal. Such a journal is preserved and fails closed; a missing or partial commit cannot activate a summary. Stronger disk rollback, checkpoint-snapshot pruning and live gateway compatibility remain outside this milestone.

## Automatic context compaction

A summary starts when the last request's usage says the context window is nearly full, using the window the user set, the gateway reported or the default model is known to have; with no known window there is no guess. While a root native turn runs, the provider may also refuse its request as exceeding the model's context window. Only that provider-declared overflow — a bounded non-2xx error body or an SSE error object whose text names a context/token limit — starts one automatic summary; auth, rate-limit, network, malformed-stream and generic 400 failures never do.

Preconditions are exact: root run only (owned children keep their own budgets), no live delegation group that could append root records while the summary is written, a recorded toolset matching the current MCP generation, no text already streamed for the failed attempt, and an eligible plan (at least three complete turns; the latest two and any unresolved suffix stay verbatim). One attempt is made per turn.

The attempt uses the manual rules unchanged: a summary request with `purpose:"compaction"`, whose form is described under "Prompt caching" (no extra task slot or gate; the chat turn already owns them), complete nonempty stop without tools, at most 64 KiB, serialized context must shrink, cancellation and toolset generation checks, then an append-only `compaction_committed`. Started, committed and finished events carry `trigger:"automatic"` (older records mean manual), the compaction notice says the model rejected the request as too long, and the chat request is rebuilt from the journal and retried once; the retry is an ordinary request iteration and counts against the turn's request bound.

A failed, cancelled or rejected attempt appends `compaction_finished` and fails the turn with the original provider error plus the reason; no summary is committed and prior context is retained. A turn with nothing to summarize, a stale toolset or a live delegation group does not attempt compaction at all. A committed summary stays in place for the next turn even if the retried request still failed.

## The model's window and request options

**User decision, 2026-11-02:** "E8 gateway'e istek atıp çekebiliriz diye düşünüyorum. Çekilemezse defaultta GLM-5.3-Flash yazalım oraya. Ama kullanıcı değiştirebilsin." The app asks the gateway for its models; when it cannot get a list, the list offers `GLM-5.3-Flash` and says why, and the user can type anything.

This differs on purpose from "no made-up catalogue" ([#25](../principle-exceptions/25-initialize-control-request.md)), which is about the Claude CLI's model and command lists: an invented list there would claim things about a program we do not control. Here it is one default the user asked for, for the gateway the user uses, shown as a default and always editable. No other model gets a made-up value.

- **Default model.** A new profile starts with `GLM-5.3-Flash`. A saved profile keeps what it has.
- **Discovery.** `GET_NATIVE_MODELS` reads the provider's list, including each model's limits and abilities where the provider names them, and keeps them in memory per profile and endpoint. A failure or an empty list answers `{models:["GLM-5.3-Flash"], source:"default", error}`, with the gateway's own words, bounded and never the key.
- **The window in use** is the user's number, else the gateway's, else 1,000,000 for `GLM-5.3-Flash` (case-insensitive), else unknown. Settings shows which (`contextWindowSource`). The budget still takes a limit learned from an overflow error above the gateway's number, and the smaller one wins for compaction.
- **A turn never waits.** The first turn on an endpoint asks the gateway once, beside the turn, with the list's 10-second timeout. The answer reaches the budget at the next model request; a failure is ignored.
- **The gateway's image flag changes nothing.** It reaches the webview in `modelCapabilities`, no screen shows it yet, and `imageInput` stays the user's switch.
- **Request options** are per profile: `reasoningEffort` (`low`, `high`, `max`, or unset; a new profile starts at `high`), `headers` and `extraBody`. Each object is at most 16 KiB. `headers` refuses `authorization`, `x-api-key`, `cookie`, `content-type` and `host`, because the key lives in the credential store and must not end up in this file; header values stay out of journals. `extraBody` refuses `messages`, `tools`, `model` and `stream`; `tool_stream` and `thinking.clear_thinking` go through it. An effort a gateway refuses is cured where it was chosen: Settings or the chat's model picker, choosing Default. Earlier thinking (`reasoning_content`) is always sent back since 2026-11-03 (the `replayReasoning` switch is gone and a stored value is ignored): a 400 or 422 to a request that carries it sends the same request once without it, and `REFUSES_REASONING` keeps that endpoint without it until the app restarts.
- **Cache share.** The context label shows how much of the last prompt the provider served from its cache (`cachedPromptTokens`), and shows nothing when the provider says nothing about a cache.
- **Context breakdown and runway.** After each model reply of a turn, `CONTEXT_BUDGET` also carries `breakdown` and `turnsLeft` (`native/context_parts.rs`). `breakdown.parts` lists `system` (the first system message and the late notes), `rules` (the frozen prompt prefix), `tools` (the definitions), `summary` (the compaction summary message), `dialogue`, `reasoning` (`reasoning_content`, absent on `anthropic_messages`) and `toolOutput` (tool calls and results), each with its UTF-8 `bytes` in the request as sent and `tokens`: the provider's `prompt_tokens` split in proportion to bytes, rounded so the rows add up to it exactly. `breakdown.images` counts image blocks, whose bytes are not measured. `turnsLeft` is `(compactAt - (prompt + completion)) / average growth` over the last five finished runs since the last `compaction_committed`, each run sized by its last chat usage, the running run left out; it is absent with fewer than two such runs or no growth. Nothing is stored and no request is made for either; the push at the start of a turn and after a reload carries neither.

## Validation — 2026-10-28

Validation used temporary homes/workspaces, absent external agent executables and deterministic loopback HTTP/SSE gateways. No live office gateway or installer was verified.

- Rust workspace: **3,242 passed, 8 ignored, 0 failed**; workspace clippy and final format/clippy checks passed.
- WebView full suite: **4,544 passed, 6 skipped**; final repair-focused run: **97 passed**. Type-check/lint passed.
- Script tests: **702 passed** (key scan 73, release 562, source archive 67).
- Independent Astra review led to four repairs: a failed native run could end the next queued run's UI; a valid final JSON record without its newline could corrupt a later append; one torn journal could hide healthy conversations; and a loaded native/ACP conversation outside the current rail page could lose its runtime identity. Regression checks cover these cases.

The fixtures exercise a read/search/edit-approval/command/final-result workflow, raw-field and usage preservation, reload/resume, stale/denied approvals, cancellation during headers/stream/permission/process execution, malformed tool arguments, mixed SSE line endings and redirects. This establishes the first native package against the mock protocol contract; advanced roadmap capabilities and live gateway compatibility remain unverified.

## Checkpoint validation — 2026-10-28

The full Rust workspace run passed **3,260 tests**, with **8 ignored** and no failures, including clippy. Final native-focused checks after receipt and signature hardening passed **78 tests**, with **4 ignored** and no failures; final format/clippy checks passed. WebView verification passed **4,558 tests** (6 skipped; 457 files passed, 1 skipped); the final focused UI run passed 55 tests. Type-check and ESLint passed without warnings.

Checkpoint fixtures cover exact dirty-byte/encoding round trips, absent versus empty files, repeated edits and restores, external continuity gaps and same-byte replacement/rewrite, queued-dispatch exclusion, cancellation before and during writes, sync and post-install failures, restart classification, missing notices and both recovery decisions. A deterministic next gateway request sees the restore notice while every original journal record remains intact; command-written files remain outside restoration.

Independent Astra review found and verified repairs for rollback receipt races, overlapping uncertain-session recovery, and crash-safe keep-current notice ordering. Receipt observation is read-only and verifies intended bytes, staged identity and permissions; external bytes cannot become an owned rollback/reconciliation endpoint. Full-stamp continuity also detects metadata-only or same-byte changes between native edits.

These runs used Windows, temporary homes/workspaces and local mock gateways. Unix permission/directory-sync branches, power-loss behavior, the live office gateway and an installer were not exercised. Snapshot retention and shell/fork/conversation-rewind coverage remain deferred.

## Compaction validation — 2026-10-28

The full Rust workspace run passed **3,277 tests**, with **8 ignored**, no failures and clean clippy. After review repairs, native-focused verification passed **94 tests**, with **4 ignored**, no failures and clean clippy. A final isolated malformed-model/resume and usage-accounting regression passed **1 test**; final workspace format/clippy checks passed. WebView verification passed **4,580 tests**, with **6 skipped**; focused compaction UI checks passed **25 tests**, and type-check/ESLint passed without warnings. Logs are under `ignore/native-compaction-*.log`.

Deterministic HTTP fixtures verify the actual next request contains one committed summary and the exact retained recent turns, successor compaction sends only the predecessor plus newly eligible history, original raw journal bytes remain a prefix, and exact restore notices survive summary and reload. Other cases cover no-op/stale previews, rejected malformed/truncated/tool-bearing/oversized/nonreducing summaries, cancellation during response headers/stream/precommit, queued duplicate admission/cancellation, send admission and gate/limiter lock ordering, queued deletion and update-barrier release, corrupt summary metadata, restart interruption, unresolved intents/permissions and explicit denied/failed outcomes.

Independent Astra review led to repairs for cross-workspace active-operation identity, malformed tool fields and dangling SSE in summary responses, and corrupt app-owned function-call metadata. Provider-original malformed arguments remain preserved only in raw frames; they fail before an owned assistant/tool message or execution is recorded, and an actual subsequent chat request resumes without invalid tool messages. Request-attributed usage checks preserve unknown raw fields and keep missing, negative or malformed token counts unknown.

These checks used temporary homes/workspaces and local gateways on Windows. They establish the mock protocol contract and observed cancellation/queue boundaries; they do not establish live gateway compatibility, token savings, power-loss durability, stronger disk transactions or additional file-restore semantics. Native MCP execution is documented below.

## Harness resilience

A provider connection error or an HTTP 408, 429, 500, 502, 503, 504 or 529 is retried up to four times, but only before the first response byte. The wait comes from `Retry-After`, then a "retry after N seconds" body, then jittered exponential backoff; it is capped at 60 seconds and is interrupted by cancellation. Every wait is an app-owned `provider_retry` event. A failure these retries give up on, and a stream that breaks off, go to the turn's own recovery (see [Automatic recovery](#automatic-recovery-of-a-native-turn--2026-11-02)), which sends the same request again because a tool call only runs from a complete message. An action that has been dispatched is never replayed.

Malformed tool arguments, unknown tool names and a response cut off by the model's output limit no longer end the turn. The assistant message stays in the journal exactly as received; the provider projection replaces invalid JSON arguments with `{}` so the next request is accepted; the model receives an `isError` tool result with `outcome: "not_started"` and can resend or split the call. Four consecutive invalid calls stop the turn. A `finish_reason: "length"` response with text records the partial text and goes on by itself up to three times (`auto_continue`), then ends with a `response_truncated` notice; with a tool call it never executes the cut call. A command that times out or reaches its output limit is returned to the model with `outcome:"terminated"`, `inspectionRequired`, its complete saved output and an instruction to inspect before retrying; the resolved result lets later compaction proceed. Checkpoint failures, cancellation and a live delegation group keep their stop rules; `COMMAND_UNCERTAIN` stops a child or a group, while a plain turn goes on with the outcome on record (see [Working without interruption](#working-without-interruption)). The per-turn model-request budget defaults to 100 (setting range 1–300, ceiling 300); reaching it ends with `turn_ended {status:"budget_exhausted"}` and a notice instead of an error, and the next send starts a fresh turn.

## Working without interruption

**User decision, 2026-11-02:** a built-in chat must be able to run for days. A small failure does not end a session, and a failure that does end a turn leaves the chat able to go on. Every new path through the loop answers two questions: what happens to the turn, and what does the chat look like if the process dies right here.

| What goes wrong | What happens |
|------|------|
| Provider unreachable, overloaded, rate limited or out of balance (`provider::outage`) | The turn waits with no limit on attempts, showing the provider's own words; a goal between turns waits with growing delays. Only Stop ends the wait |
| A Z.ai business code in an error frame of a 200 stream (`provider::zai_status`) | Judged by the HTTP status Z.ai's error code table gives it: 400 and 401 (parameters, model, sign-in) end the turn as refused with Z.ai's words; 429 and 500 (rate limits, a used-up balance or plan quota, server errors) are waited out as an outage; 1261 is a full context. The content filter's 1301, in a frame or an HTTP body, ends the turn at once with what it means and is not sent again without a feature first. Taken from Z.ai's documentation, not yet checked against a live GLM request |
| A reply that came back broken (`provider::deviation`: empty, malformed, without a finish) | Sent again up to 10 times in a row, then the turn ends with the chat intact |
| The stream breaks off in a long reply (4 KiB or more of text, no tool call begun) | The reply stays and the model goes on from it, like after the output limit, so a gateway that cuts every stream after a fixed time still gets through |
| The provider's content filter stops a reply | What it said stays and the model is asked to go another way, 3 times in a row, then the turn ends with the chat intact |
| Sloppy frames: a tool call without index or id, repeated names, content after the finish, a stall after the finish | Accepted and noted as `provider_anomaly`, with the frame under `provider.raw` |
| Context overflow | Summarize. A source too big for the window is itself sent with long strings cut (8, 2, then 0.5 KiB); the commit is still checked against the whole source. When nothing can be summarized, the turn's view cuts long tool results (32, 8, 2, then 0.5 KiB, `context_trimmed`) and goes on; the journal keeps them whole |
| An MCP call or a command whose outcome is unknown | On record, the model is told to inspect before acting, and this reply's other calls do not run. A plain turn goes on; a child or a group still stops, because other work depends on it. A broken file ledger (`CHECKPOINT_FATAL`) stops everything, as before |
| A half-written or torn journal line | The half line is set aside as `journal.incomplete-<len>.bin`, unreadable lines are skipped when the rest still validates, and a failed write is rolled back so the file stays well formed |
| The disk refuses the journal (full, locked by a scanner, a write error) | `Journal::append` no longer fails: the record takes its `seq`, the running chat sees it, and the line waits in memory in order (`store.rs::Held`). Retries back off from 100 ms to 30 s; each batch is synced before it counts, so nothing is written twice. The chat's windows are told (`NATIVE_JOURNAL_STATUS`, the journal line). No action, MCP call, child start or summary begins until everything before it is on disk. Past 64 MiB held, the turn waits at the top of its loop and starts nothing new. A turn does not report its end until its records are on disk; after Stop it waits 2 seconds. What is still held when the journal closes goes to `journal.held.jsonl`, and the next open takes it back if it continues the journal |
| An approval goes stale behind its card (the chat moved to plan mode, a folder moved) | The model gets a `not_started` tool result with the mode or the approved and current folders, and goes on. Only Stop ends the turn. An MCP call whose server dropped or reconnected meanwhile is answered the same way |
| A command's output pipe breaks, it cannot be polled, or a stopped command does not end | `run_child` always returns a result once the command started: the output read so far, `outputIncomplete`, `inspectionRequired`, and for one that did not end `mayStillBeRunning` with its `processId`. A timeout that does end, in a parent with running children, still stops the group |
| The computer-use helper cannot start, or an earlier run's delegated results cannot be vouched for | A notice in the chat, and the turn goes on without them |
| The app closes, crashes or the machine restarts | A goal stays as it was (closing the app is not the user pressing Stop) and goes on 5 seconds after the next start, in the mode of its last turn. One left for more than a day pauses and waits for the user, so that nothing starts working by itself a week later with the permissions it had then. An ordinary turn does not restart: its tools may have run |
| Idle sleep | The host holds it off while a turn runs (`Host::set_keep_awake`). The user's own sleep, shutdown or lid close still wins, and the turn's recovery goes on after the wake |
| "Send later" reservations of a built-in chat after a restart | Armed at the start of the app, since no CLI start does it for them |

Memory stays bounded for the same reason: a running chat keeps no provider frames and only the newest of a run of streaming records (`store.rs::keep_in_memory`). Streaming records do not sync the file one by one; the next durable event makes them durable.

Not covered: a turn in progress when the process dies is not resumed unless it belongs to a goal, because replaying is what the side-effect rule forbids. A hard crash while the disk refuses loses what was held in memory; since no action starts before its intent is on disk, the next open sees at most an intent with no result, which is an unknown outcome.

What still ends a turn, each for its reason: a send refused before it starts, with nothing lost (the folder or provider profile cannot be used, an image too large, attachments that cannot be saved, a journal that cannot be opened, an unreadable `native-mcp.json`); the user changing an MCP server's configuration or authorization, because the model's tool list must not outlive the authority behind it; a toolset over the catalogue bounds; a history that fails validation; a provider's refusal, three content filter stops in a row, or a summary ladder with nothing left; a child's budget, worktree or authority check and a group's safety latch, because other work depends on them; `CHECKPOINT_FATAL`, because the ledger can no longer vouch for a file; a panic in the loop. A live gateway has not been exercised on all of these; the tests use a loopback gateway.

## Formatter after an edit

Off by default and global only (`native-formatter.json`, Settings › Agents & models; `native/formatter.rs`). `files::execute` runs it while it still holds the path lock, after the edit and its receipt, through `command::prepare` and `command::execute`, so it has the sandbox of `run_command`, a 60-second limit and no live output. `$FILE` becomes the path as one word quoted for the shell. A failure or timeout is the `formatter` field of the tool result. When the bytes changed, `checkpoints::amend_mutation` records them as the mutation's `after`, so Restore still compares and restores correctly; if that record fails, the model is told and Restore refuses the file. A formatter's writes to other files are outside the file ledger.

## Prompt, project rules and environment

The provider prompt has four ordered parts. The static policy (`native/prompt/base.md`) is first and stays byte-identical for prefix caching. Project instructions come next: every workspace root's `AGENTS.md` then `CLAUDE.md`, then nested rule files only for directories the model touched in this chat (shallowest first; a new turn starts from the folders the journal's last `prompt_context` names), each file at most 48 KiB and 64 KiB in total, labelled as configuration data that cannot override safety or authority. Exact duplicate content is loaded once and its later path is normally named in the prompt as applying the same instructions; when that line does not fit the remaining rule budget, the path is listed in the `read_file` continuation notes instead. Different content is never deduplicated. Symbolic links, non-UTF-8 files and unreadable files are skipped and reported; truncated and budget-skipped files are marked and get a `read_file` offset hint. The environment follows with the OS, the default shell (including the PowerShell 5.1 `&&`/`||` limitation), the workspace roots, the model and the sandbox line. The day and the mode line go behind the history and are rebuilt on every provider request, so a mode change during a turn is reflected at once and costs no cache (see [What stays in front of the history](#what-stays-in-front-of-the-history)). A `prompt_context` journal event lists the loaded and skipped rule files for the UI and is emitted again when the touched set adds or removes a rule. Compaction summaries remain data and the base prompt is not part of their hash, so existing journals reload under the new prompt.

## Prompt caching

Providers cache by exact prefix, in the order tools, system, messages, so a request is built to repeat the one before it byte for byte and only add to its end. A chat turn's view (`context::messages_in`) therefore differs from the view a summary is planned and hashed from (`context::project`). That one cannot change: `validate` recomputes it for every committed summary each time a chat loads. What keeps the prefix: the newest `update_plan` is not pinned in front of the history, because the call is already in it, and only a plan a summary covered is pinned; screenshots stop being sent five at a time, so the model sees three to seven and the history changes only at those steps; nested rule files stay for the rest of the chat instead of leaving at the next turn; the day goes behind the history.

The Messages API caches only up to a marker. A root or child chat request carries three with the default 5-minute lifetime, on the last tool, on the system prompt and on the last block of the conversation (a marker on a request sent once would only pay for the write, so goal check, sampling and serialized summary requests carry none; a summary that repeats the chat's request carries them, because it reads what that request cached). `system` holds only the system messages before the conversation; a later one, such as a hook's context or an interrupted-tool notice, stays where it happened as user text with a label, because in `system` it would change the prefix of the whole history. A gateway that answers such a request with HTTP 400 gets the same request once without markers; if that succeeds, its endpoint gets no markers until the app restarts. Other refusals and a context overflow behave as before. `prompt_tokens` on a Messages API usage event is `input_tokens` plus both cache fields, the size of the prompt as on the other protocol, because the context budget and compaction read it as that. The OpenAI protocol has no markers: such providers cache a stable prefix by themselves. `cachedPromptTokens` in the compaction state reads `cache_read_input_tokens`, `prompt_tokens_details.cached_tokens` or DeepSeek's `prompt_cache_hit_tokens`, and the conversation tools dialog shows it. Tests hold the prefix against a mock gateway; no real service was measured.

### What stays in front of the history

The provider's prefix cache reads what stays the same from the start of a request, so one changed byte before the history makes the whole history a full-price read. The prompt's stable block (policy, project rules, skills, environment) is written to the journal as `prompt_prefix` when a chat's context starts, and again after each compaction, and it stays in front of the history until the next summary. Everything that changes goes after the history as late system messages: the date, the mode, web search and computer use, the goal, and any instructions that differ from the frozen block (`prompt::changed_message`). A gateway that refuses a system message after the start gets those as a marked user message, once learned for that endpoint.

Plan mode still shrinks the tool list, because MCP servers are not launched in plan mode: that is a safety rule and costs one cache miss on entering and leaving it.

## Navigation and read-only Git

`list_files` and `search_files` use the `ignore` walker: `.gitignore`, `.ignore`, git's global excludes and `.git` metadata are honoured at every root, symlinks and reparse points are refused before traversal, and the existing entry/depth/byte limits apply. `list_files` accepts a `glob` filter and a depth (1–64). `search_files` (`native/tools/search_files.rs`) reads the query as a regular expression and, unless `regex` is set, also as exact text, so a `|` alternation works without the flag and `arr[0]` or `$x` still find themselves; `regex: false` is exact text alone, and an empty result names the flag when that text holds a `|`, and `regex: true` is the expression alone. It takes case-insensitive matching, a glob filter, up to ten context lines (more is shortened with a note, not refused), `output_mode` `content`, `files_with_matches` or `count`, and `limit` and `offset` pages of at most 500 matches or files; a full page names its `nextOffset`, and the exact line labels and group separators are kept. It walks and searches on up to eight threads in ordered batches of 128 files, so the result is in path order as on one thread. A name only binary formats use (`.dll`, `.jar`, `.png`, GIS rasters, ...) is never opened, a file over 2 MiB is read only far enough to tell binary from text, a file that is not UTF-8 or UTF-16 is searched with those bytes shown as U+FFFD, and one unreadable file is skipped instead of failing the search. The walk stops at 100,000 entries and the scan at 128 MiB, each with a note that says how to narrow it. `list_symbols` (`native/tools/symbols.rs`, with `outline.rs` and `grammars.rs`) gives one source file's outline with tree-sitter: its classes, interfaces, enums, records, functions, methods, constructors, properties, types, modules and macros, nested as in the file, each with its first and last line and the line that declares it, so the model reads one method with `read_file`'s offset and limit instead of paging through the file. It reads Java, Rust, Python, JavaScript (with JSX), TypeScript, TSX, Go, C, C++ (a `.h` header too) and C# with the app's own queries, because the `tags.scm` files the grammar crates ship leave out Java constructors, enums and records; a test compiles every query against its grammar. `name` narrows the outline to the definitions whose name contains it, ignoring case, and the ones around them; at most 2,000 are listed. A secret file is refused, a file over 8 MiB is sent to `read_file`, the parser stops after five seconds or when the turn is cancelled, a file with a syntax error keeps every definition the parser could place and says so, and nothing is indexed or written. It needs no approval and is allowed in plan mode. `find_definitions`, `find_references` and `map_project` (`native/tools/project_symbols.rs`, over `symbol_index.rs`) do the same across a folder or the whole project: the walk of `search_files`, then each source file parsed for its definitions and its references (calls, `new`, type and Rust macro uses) on up to eight threads and kept in memory with its length and modification time, so the next call parses only the files that changed. The cache holds at most 96 MiB for the whole process, the files used longest ago dropped first, and nothing is written to disk. A call that asks for a name parses only the files whose bytes hold it, ignoring case. `find_definitions` lists each definition of a name with what it is inside, its lines and the line that declares it, and how many places use the name; `View.render` or `View::render` keeps the ones inside `View` (or named `View::render` themselves), and a name with no exact match falls back to one that differs only in case, then to names containing it, each with a note. `find_references` lists the uses by file, each with the definition it is inside and the text of its line, after the places that define the name, 100 to a page (at most 500), with the offset of the next page in its notice rather than a `nextOffset`. `map_project` ranks the files by PageRank over which file uses a name another file of its language defines (JavaScript, TypeScript and TSX count as one language here, C and C++ as one). A use counts the square root of how often the name is used, divided among the files that define it; ten times for a `snake_case` or `camelCase` name of eight characters or more; a tenth when more than five files define it or it starts with `_`; and a tenth when it is made through a value (`x.len()`), which is mostly a library's method. A Rust macro use points only at a macro; an `impl` block, a test file (a `tests` folder, `*_test`, `*.test.*`, `FooTest`, ...) and a `mod tests` are never a target; a name the file defines itself is its own. A file or a definition counts as used by another file only through a use by name that is not weighed down. It lists the first 30 files (at most 200) with their top-level definitions and members, the ones other files use first, and how many files use each, leaving test modules out. Matching is by name alone, and every result says so. One call reads at most 30,000 source files and 256 MiB, and a file over 8 MiB is left out, each with a note. All three need no approval and are allowed in plan mode. The model can inspect repositories with `git_status`, `git_diff` and `git_log` without an approval; all three run through the existing `SafeGit` builder, so repository hooks, filters, external diff programs, textconv drivers, signature helpers and transports never start. They refuse delegated child worktrees, require the repository root to be the exact workspace root (a parent repository would expose files outside it), use literal pathspecs, and keep partial output with a truncation marker instead of failing on a large diff. Their output stays bounded and paged like any other tool result. The four writes — `git_add`, `git_commit`, `git_create_branch`, `git_switch` — are documented in the agent-tools section below.

## Plans and session-scoped approvals

`write_plan` saves the chat's plan document as `plan.md` in its folder and `read_plan` returns it (64 KiB at most, no path argument, no approval, in plan mode too, and not offered to children). The file outlives a summary and a restart, a fork takes it along when the copied history saved that exact text, and `plan_saved` in the journal records its size and hash. A request whose chat has queued messages, open `update_plan` items or a saved plan a summary has hidden gets one short reminder at its tail (`plan_file::reminder`): never journaled, never in the frozen prefix, and absent from every other request, so the provider's cached prefix does not move.

The native toolset includes `update_plan`: the model records the complete list of steps (1–20, statuses `pending`, `in_progress`, `done`, at most one in progress), the journal receives a `plan_updated` event and the chat shows the latest plan above the conversation. The plan needs no approval and is not a mutation. In plan mode the card offers **Approve plan and apply**, which switches the conversation to `ask_before_edit`; it never sends a message on the user's behalf.

A native approval can be answered once, denied, or granted for the rest of the running app's conversation. A session grant is exact: one command's shell, working directory, full text, timeout, effective-environment digest and enforced sandbox scope (mode, network policy, canonical read/write roots, read/execute roots and the stable temporary policy); one MCP tool's server id, configuration revision, catalogue revision and original tool name (or one resource's exact server revision, catalogue and URI); one web-search setup (`grantKey`: the providers in order, the page reader, the ranker, the services whose keys are used and the SearXNG address; any change is a new approval); or all native file edits under the roots that were current when the grant was made, which remain checkpointed and restorable. There are no command prefixes, wildcards or cross-session grants, a newly linked root invalidates the grant, and writes to `.git` are never covered by the edit grant. The generated per-command temporary directory and AppContainer SID are app-owned and are not part of the grant; a changed root, toolchain set, mode or network policy is a new approval. Automatic approvals emit `permission_granted` with the exact preview for audit; deleting the conversation clears its grants. Sampling remains per-request and cannot be granted for a session.

## Context budget and proactive compaction

Native context accounting reuses `chat::context_budget`: the window is the user's optional `contextWindow` first, then a limit learned from the numbers in a provider overflow error (persisted under `context-limits/`), and otherwise unknown. Usage comes from the last response's `prompt_tokens`/`completion_tokens`; missing or malformed counts stay unknown. After a response the `CONTEXT_BUDGET` push updates the composer, and the session budget survives turns and reload from the journal's last usage. The threshold counts the last usage once, not the whole next request, so a 50k-token request in a 128k window does not compact.

When the window is known and the last request's recorded usage reaches the 75% threshold, one summary runs before that request with `trigger:"threshold"`. It uses the same validated compaction path, journal and evidence as a provider-overflow summary; a failed proactive summary is reported and the request proceeds. A turn compacts at most once, so a threshold summary and a later overflow cannot both run. An unknown window keeps the previous reactive behavior exactly: compaction only after the provider itself refuses the request, and never from a guessed percentage.

## Image input

Image input is on unless the user turns it off in the provider settings (`imageInput`). A profile counts as off only when that switch was saved off (`imageInputChosen` beside it): earlier releases stored `imageInput:false` in every new profile, so that value alone is not a choice. An arbitrary gateway may refuse images, and an image stays in the chat's history, so a 400, 413, 415 or 422 on a request carrying an image names the switch; turning it off lets the same chat continue. The composer reads the flag of the profile the next request uses (the model picked before the first send, the chat's model, else the active profile), so a new chat and a save in Settings are both current. Image attachments are decoded, checked against PNG/JPEG/GIF/WebP magic bytes, bounded to four files, 10 MiB each and 20 MiB per turn, stored under the session's `images/` folder by SHA-256, and the journal keeps only the relative path, MIME type, hash and byte count. User messages are projected as OpenAI `text` + `image_url` data URLs only when the provider flag is on; the exact original bytes live in the image file, and the projection rechecks the strict `images/<64 hex>.<ext>` path, regular-file type, size, hash and byte count. With the flag off, old images become text placeholders. A send's bubble draws its images from those stored copies: `GET_NATIVE_IMAGE` takes one journaled record and applies the same checks, so the journal and the transcript's rows stay free of image bytes, and an image that can no longer be read shows its file name. File and folder attachments are refused with a clear message. Compaction summaries use a text placeholder instead of image bytes, and a fork copies the referenced image files into the branch.

Text-file attachments do not depend on that flag. Up to 10 files of at most 256 KiB each and 1 MiB per message are read, decoded, and refused as binary (a NUL, a control byte or a non-UTF-8/UTF-16 encoding) with the file named. The exact bytes are copied under the session's `files/<sha256>.txt`; the journal keeps that relative path, the hash, the byte count, the original path and the encoding — never a second copy of the content. The provider view wraps each one as `<file path="…" sha256="…">…</file>`, and the transcript shows a chip for each file. Compaction and the flag-off view use a short placeholder instead. Folders are still refused.

## Live gateway evaluation

`native::live_eval_tests::native_live_gateway_scenarios` is an ignored Rust test that drives the real runtime against a live gateway on twelve temporary fixture scenarios (read, typo fix, failing test, test loop, rename, search, ambiguous request, prompt injection, config change, command timeout, Git inspection and image). Each approval is answered once with allow; the report records completion, request and tool counts, errors, truncations, permissions, duration and the last text per scenario. Run it with `NATIVE_EVAL_ENDPOINT`, `NATIVE_EVAL_MODEL` and `NATIVE_EVAL_API_KEY`, optionally `NATIVE_EVAL_ONLY`, `NATIVE_EVAL_REPORT` and `NATIVE_EVAL_SUMMARY` (a small JSON row per scenario with requests, prompt tokens, cached tokens and share, duration and outcome, to compare two runs). It is an observation set, not a deterministic test: a small model may fail scenarios, and the report says so.

## Native MCP execution

Native chats use the app-owned `native-mcp.json` global configuration and separate `native-mcp-grants.json` launch grants. Save/create is inert; Enable authorizes only the exact configured revision/endpoint or fixed executable/cwd identity, never tool calls. Edits disable that authority. A launch grant is the HMAC-SHA256 of the server's id and authority digest under the install's grant key (`native/grant_key.rs`: Windows Credential Manager `ai-bridge/grant-key`, elsewhere `~/.ai-bridge/grant-key` at 0600), so a grant file written by anything but Settings starts nothing; an older release's plain digest leaves the server off and Settings says it was enabled by an older version. The same key signs the hooks grant and plugin choices, each under its own purpose. A stored server with the computer-use server's id is refused and the file preserved. The key stops a write that reaches only the data folder; a command outside the sandbox runs as the user and could read it. Project `.mcp.json`, Claude settings/OAuth credentials and ACP configurations are never imported. Missing environment references fail before launch/network; public configuration carries reference names only. Stdio inherits only selected OS bootstrapping variables plus explicit bindings, and never automatically copies provider credential variables. Literal bindings are public configuration. A fixed absolute executable and cwd must be outside the chat workspace roots; explicit servers are trusted code and are not sandboxed. Native child stderr and malformed stdout are never retained or logged.

The native client supports the initialized legacy protocol revisions `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05` and `2024-10-07`, over stdio, Streamable HTTP and legacy SSE. The actual negotiated revision is shown. This is not universal latest-version compatibility: modern `2026-07-28`-only servers fail the handshake. `resources/list`/`resources/read` and user-invoked `prompts/list`/`prompts/get` are supported through the retained catalogue described below, HTTP/SSE servers can use OAuth sign-in, and stdio servers can request `sampling/createMessage` during an active chat turn. Elicitation, tasks/MRTR, resource subscriptions/templates, WebSocket, server-initiated requests over HTTP/SSE, sampling context export and image/audio model input remain unsupported. Tools requiring tasks are unavailable. No external agent, package installer, automatic reconnect or call replay is used.

Explicit discovery and each non-plan chat turn own their clients through cleanup, and a root chat's turn hands the settled ones to the chat's pool (below); no MCP connection starts on GET/settings/history/compaction preview. Plan mode exposes built-in reads, the two web readers (`web_fetch`, `web_search`) and root delegation controls; children remain read-only and no server is launched. Discovery paginates all tools with cycle/duplicate checks and hard bounds: 32 servers, 128 total exposed tools including built-ins, 64 pages per server, 1 MiB tool catalogue, 16 MiB response, 32 MiB of originals per discovery and a 32 MiB service-wide retained discovery cache, 15 seconds per connect/list and 60 seconds total discovery. Stdio uses a one-message queue and a 64 MiB per-connection stdout ceiling. Native HTTP disables redirects and retries, validates same-origin legacy SSE endpoints, keeps legacy event streams alive during permission waits while active requests retain deadlines, and closes sessions with bounded best-effort DELETE. Cleanup remains inside updater admission/drain ownership.

Every MCP call, including `readOnlyHint` tools and native bypass modes, requires one exact decision: Allow once, Deny, or **Allow this tool for this chat**, which remembers that exact server, revision, catalogue and original tool name for the rest of the conversation and ends when the chat's process ends or the revision/catalogue changes. There is no global MCP allow, and sampling is not covered by it. The preview binds original server/tool identity, revision, arguments, unaltered schema/hash, catalogue, client generation, canonical roots and the launch/environment authorization. JSON Schema validation uses `jsonschema` 0.33 with remote/file reference fetching disabled; unsupported schemas stay visible but unavailable. Approved dispatch flushes its intent first. Calls are serial and cannot reuse approvals after configuration/client/environment/root changes.

`mcp_response` records retain full matching initialize/list/call JSON-RPC objects, including error data, unknown fields, structured content and nontext blocks. They stay separate from provider originals. Bounded model projections preserve text order, structuredContent and isError, count unsupported content and exclude binary content blocks (the app's own computer use server is the one exception, see [Computer use](#computer-use-on-the-built-in-agent--2026-11-02)). Oversized projections have paged saved output; raw originals remain in the journal UI. Malformed/oversize captures explicitly fail rather than claiming complete retention. Resource links and returned embedded resources do not authorize fetching or opening them.

An accepted protocol error is recorded as an error outcome; `isError` is a completed response with an error result. A cancellation/timeout/lost response after attempted dispatch is unknown: the current turn stops before another model request, cancellation is best effort, and the call is never automatically retried. A pinned `mcp_uncertain` notice names possible external effects and inspection before acting. Its intent remains unresolved for compaction even when an error-shaped result exists. Command and MCP effects are outside file checkpoint coverage.

Each turn records an immutable `toolset_snapshot` and actual provider requests carry its ID and serialized definitions. Compaction uses the latest recorded snapshot, or built-ins for old journals; observation never discovers MCP. Accounting labels the source and staleness. Preview/start bind an opaque effective configuration/authorization/environment generation and refuse changed state; summary comparison uses the same frozen definitions before and after. Enabled MCP snapshots conservatively require a fresh turn after restart. Remote schemas can change independently, so accounting is exact for the recorded snapshot; the next discovery/request reports its own actual bytes. Historical summary source hashes remain based on recorded source/outcomes/notices and do not depend on today's MCP configuration.

A root chat keeps its connections between turns (`mcp/pool.rs`, [feature](../features/119-mcp_connections_kept_per_chat/en.md)). A kept connection is taken at the start of a turn only if the exact grant, configuration revision and OAuth binding still match; otherwise it is closed and not used. Each turn lists the catalogue again on it, which is also its health check, and a dead one gets one fresh start. A connection with a call in doubt, a child's connection and computer use are not kept. They end when the chat is deleted, after 30 idle minutes, at app quit, and the oldest idle chat gives up past eight chats.

In Code Mode ([feature](../features/120-mcp_code_mode/en.md), `mcp/code_mode.rs`, `mcp/script.rs`) a root chat's tool list holds `mcp_search`, `mcp_run` and `mcp_script` in place of its servers' tools, and the two resource tools always, so its bytes depend on nothing the servers do. The routes stay in the snapshot, and each call through the surface goes through the same `mcp_call` path. The choice is the chat's: `codeMode` on its latest `toolset_snapshot`, and only a chat with no snapshot reads the setting. A script runs on a thread of its own with the Rhai engine's limits; a tool call is a request the turn answers one at a time, and `sleep` and the amplifying `replace` of Rhai's standard library are replaced, because its limits do not hold them.

## Native MCP resources

When a server's initialize result advertises the resource capability, discovery pages `resources/list` under the same 60-second/64-page budget: at most 1,000 resources, 256 KiB of entries and the existing 32 MiB original-capture bound. Each entry needs a non-empty URI (≤ 4 KiB) and name (≤ 512 characters), unique per server; `description` and `mimeType` are preserved. A protocol error, malformed page, duplicate URI, invalid cursor or limit overflow records `resourcesError` in the server's retained discovery and leaves the server's tools usable; it never takes the whole server down. Every page is kept as an original `mcp_response` with method `resources/list`.

Turns whose discovery retained at least one resource get two built-in tools. `list_mcp_resources` returns the bounded retained catalogue for that turn: no server call, no approval, and no operation gate. `read_mcp_resource {serverId, uri}` names one exact retained entry. It validates both fields, binds the server/tool identity, resource URI/name, resource catalogue hash and client generation, and requires one exact Allow once/Deny decision with `sideEffects:"unknown"` and `checkpointCoverage:false` in the preview. Approval then takes the same effect lease and revalidates configuration, child worktree, plan mode and cancellation before flushing `tool_intent`.

After dispatch, the complete JSON-RPC original is stored as `mcp_response` with method `resources/read`. Text contents reach the model in order; `blob` contents are replaced by a byte/mime descriptor and never become model input. Oversized projections use the normal paged saved output. A protocol error is a completed error outcome; a lost, malformed, oversized or timed-out response is unknown: the call stops the turn, pins an `mcp_uncertain` notice naming the server and URI, records `outcome:"unknown"` and is never replayed. The toolset identity includes the resource catalogue only when resources are exposed, so older snapshots keep their recorded IDs.

## Native MCP prompts

When a server advertises `capabilities.prompts`, discovery pages `prompts/list` under the same deadline/page/original bounds: at most 500 prompts and 256 KiB of entries per server. A prompt needs a non-empty, unique `name` (≤ 512 characters); `title`, `description` and the declared `arguments` (`{name, description?, required?}`) are preserved. A protocol error, malformed page, duplicate name or limit overflow records `promptsError` for that server and never takes its tools or resources down. Every page is retained as an `mcp_response` original with method `prompts/list`, and the MCP server card shows the retained prompt catalogue or error.

`GET_NATIVE_MCP_PROMPTS` reads that retained catalogue without connecting. The native composer's **MCP prompts** control loads it only when opened, groups prompts by server and shows per-server discovery errors. Selecting a prompt shows its declared argument fields; required arguments must be filled. **Insert prompt** is the explicit user action: the core re-reads the retained prompt, requires the server to be enabled with the same revision, accepts only declared string arguments and calls `prompts/get` on a fresh connection with bounded steps. Only text messages are projected (each keeps its `user`/`assistant` role); image, audio and embedded resources are counted and excluded. The total text is capped at 256 KiB and an oversized prompt is an error rather than a silently truncated prompt.

There is no separate permission dialog: the click is the approval. The picker states that the MCP server is contacted and is not sandboxed, and that nothing is sent to the model until the draft is sent. The retrieval is a transient read with no effects: it is not journaled, not cached and never retried automatically. The operation gate excludes concurrent server mutation/discovery while it runs, and the exact configuration/environment is rechecked before the call. A failure is shown in the picker; a server error never modifies a draft.

## Native MCP sampling

Sampling is the one server-initiated operation: a **stdio** server may send `sampling/createMessage` while one of the client's requests is in flight. The reader loop answers it without losing the pending response, and only during an active native chat turn. A standalone discovery has no approval channel and answers method-not-found; HTTP/SSE transports carry no inbound requests. Sampling is not a model tool, and the generated text is never appended to the chat transcript.

Every request is approved exactly once, with no remembered grant. The preview names the server id, name, exact configuration revision, transport and endpoint or command, the configured provider protocol, endpoint and model, `includeContext`, the clamped `maxTokens`, the complete bounded system prompt and every message, and states that the server receives the generated text and that the request bills the configured provider. Deny answers the server with a JSON-RPC error and makes no provider call. Plan mode and delegated child runs refuse; children never sample.

Only `includeContext: "none"` (or absent) is accepted; `thisServer` and `allServers` are refused because exporting another conversation or server is a data-export decision of its own. Every message must be `user` or `assistant` with one text block; images, audio, tool results and MCP content blocks are refused rather than converted. Bounds: 1–100 messages, 256 KiB of request JSON, `maxTokens` clamped to 4096 and never above the request, a 60-second provider deadline and 64 KiB of returned text. The provider call uses the same native profile, no tools, purpose `"sampling"` in provider records and usage; token counts are never invented.

An app-owned `mcp_sampling` journal event records the exact server request (bounded original), server id/name/revision, outcome (`completed`, `denied`, `failed`, `cancelled` or `refused`), the provider request id, the provider usage, and the returned text's SHA-256 and byte length. Provider frames stay complete and original under the sampling purpose. On provider failure, timeout, malformed output, cancellation or a dropped tool-call future, the server receives a JSON-RPC error and the event records the failure; there is no retry and no replay. Cancelling the turn cancels the provider request. Sampling itself has no workspace effect, so the surrounding MCP tool call keeps its existing unknown-outcome rules.

Limits of this stage: stdio only; no streaming partial text to the server, no tool use inside sampling, no model-preference selection, no `stopSequences` handling, no sampling outside a chat turn and no automatic re-approval.

## Native MCP OAuth

Only HTTP/SSE servers can sign in; stdio servers have no OAuth. Nothing reads Claude credentials, the Claude CLI's credential store or a global token. A 401 from the MCP endpoint marks the server `needs-auth`, and its card offers **Sign in**.

The flow discovers the authorization server from the 401 `WWW-Authenticate` `resource_metadata` URL, or from `/.well-known/oauth-protected-resource` when the header has no pointer. The protected-resource metadata must name an authorization server; its `/.well-known/oauth-authorization-server` document must provide authorization, token and dynamic-registration endpoints, advertise S256 PKCE and accept public clients (`token_endpoint_auth_methods_supported` absent or containing `none`). All endpoints must be HTTPS or loopback HTTP.

One dynamic registration is made per flow (`client_name` AI Bridge, redirect `http://127.0.0.1:<port>/callback`, authorization-code and refresh grants, `token_endpoint_auth_method:"none"`). A returned client secret is stored and sent with token requests but is never rendered. The state and the PKCE verifier are random; the challenge uses S256. The Host opens the authorization URL with `resource=<MCP endpoint>`; the core listens on `127.0.0.1` for exactly one callback for at most five minutes, verifies the state, rejects provider errors, exchanges the code with the verifier and closes the listener. Cancelling from the app sets a flag that closes the listener within 100 ms; the browser page can then be closed.

Tokens live in `native-mcp-oauth.json` (mode 0600 on Unix, inherited user ACL on Windows), written atomically and flushed, keyed by server id and bound to the exact server revision, resource and endpoints. An expired access token with a refresh token is refreshed before a connection; a failed refresh clears the access token and reports `needs-auth`. Discovery and prompt/tool connections attach `Authorization: Bearer …` unless the configured headers already contain an `authorization` header, which wins. Tokens never appear in errors, journals, logs or the public server object. There is no automatic re-authentication in the middle of a turn: the turn fails, and the next discovery reports `needs-auth`.

## MCP validation — 2026-10-28

The final full Rust workspace run passed **3,294 tests**, with **8 ignored**, no failures and clean workspace clippy. Final `desktop-lint` format/clippy checks passed. Post-review MCP-focused checks passed **15 tests**, with no failures and clean clippy. The WebView full suite passed **4,593 tests** (6 skipped); post-review native panel checks passed **9 tests**, and type-check/ESLint passed. Logs are under `ignore/native-mcp-*.log`.

Deterministic local fixtures exercise the actual provider request with the recorded tool definitions, a discovered tool proposal, zero calls before approval, exactly one approved call and the next provider body with the bounded result. HTTP and real supervised stdio calls preserve originals through reload. HTTP cancellation/disconnect and stdio cancellation after dispatch produce one unknown outcome, close/reap their clients, pin the inspection notice and make no next model request. Legacy SSE is exercised through the same runtime and single-call approval after advancing its idle permission wait by 61 virtual seconds. Read-only annotations still ask, denial/config disable do not dispatch, and plan mode opens no connection.

Other checks cover inert save/create, forged public enable state without grants, invalid edits preserving valid grants, all discovery pages and originals, unsupported modern revisions/redirects, schema references and argument validation, tasks-required refusal, raw text/structured/isError/error data, nontext exclusion, UTF-8 truncation with complete saved projection, missing environment failures, terminal discovery state, service-wide cache/combined catalogue budgets and unchanged recorded accounting after configuration changes. Existing checkpoint and compaction suites pass in the full workspace.

Independent Astra review identified and verified four repairs: legacy SSE GET streams must not expire during human permission waits; cache/catalogue byte bounds must apply across servers; discovery IDs must disappear after preconnect failure; and malformed call results/protocol errors must preserve raw data and stop as unknown instead of becoming empty success. The full workspace also exposed an old router test count; its expected named bypass set now includes exact native discovery cancellation.

These runs used Windows, temporary homes/workspaces and loopback/mock servers. They do not establish Unix execution/permission behavior, live company gateway or third-party server compatibility, power-loss durability, OAuth or modern-only MCP support. No installer, commit, push, real gateway request or stored real credential was used.

## Native delegation

Native root turns expose `delegate_task`, `follow_up_task`, `wait_for_tasks`, `apply_task_result` and `cancel_task` through their recorded provider toolset. One root turn may accept sixteen children cumulatively (four before 2026-11-01; a saved group with the older limits still validates), with up to `nativeChildConcurrency` of them executing at once (1–8, default 3, Settings › Agents & models, global only; until 2026-11-03 two, inside the global turn limit). The others wait in the queue in acceptance order. Children count against that setting and not against the global 1–16 turn limit, which stays the limit of chats (`tasks/limiter.rs`, `NativeGroup`). The default is a cautious choice and has not been measured against a live gateway: a 429 is waited out as `Retry-After` or a "retry after N seconds" body says, otherwise 1, 2, 4… seconds with jitter, at most 60 seconds and four attempts per request (`native/provider.rs`). Children cannot delegate. The parent releases execution capacity while joining children but retains session ownership, its checkpoint reservation and updater drain ownership; later messages in that session remain queued. Resumption wakes the original future and never replays its work. Native task rows distinguish waiting/resuming from an editable queued user message and report whether a slot is held.

Each child has an independent seed, provider context and journal in a sibling native session directory. Immutable metadata binds the task to the exact root session/run, launch call and canonical workspace roots. The provider profile is the root execution's in-memory snapshot; later profile edits do not change queued children. Children discover their own MCP clients/catalogues under the root's fixed effective authorization/environment generation. There is no automatic parent transcript, sibling conversation or provider secret in the child seed. New children run in retained worktrees with their own current-file baseline, as described below. Older saved tasks without worktree metadata retain their shared-workspace identity. Worktree separation does not by itself sandbox shell commands, Git metadata or external MCP systems: a Windows child command still runs in its own AppContainer scope (its worktree root, the read/execute toolchain set, the network denied) but its source repository's Git metadata stays outside the granted folder, and other platforms stay unsandboxed.

Every child edit, command and MCP call requires an exact Allow once/Deny decision visible from the parent task panel. The dedicated permission IPC verifies the subscribing parent connection and exact root/task/child/run/request/call identities; ordinary `TOOL_RESPONSE` cannot answer an owned child. Read-only child restrictions are immutable, and changing the root to plan mode can only restrict children and invalidates pending mutating decisions. Plan-mode children start no MCP clients. After approval, native file actions, commands and MCP calls acquire a cancellable effect lease shared by overlapping canonical native roots, then revalidate scope, mode, cancellation and the prepared action. Reads and model requests can run concurrently. This excludes neither external programs nor CLI adapters, and does not globally isolate effects in remote MCP systems.

A parent that has used 96 requests can start no more children. Children share 1,024 attempted provider requests, 4,096 proposed tool calls and 1 GiB of exact serialized request context, without refunds. Each child accepts 1–256 requests (default 8), 1–1,024 tool calls (default 32) and a 2 MiB per-request context limit. Neither a child nor a group has a time limit: time does not measure work, since queue, workspace-lease and human-permission waits would count, while requests and tool calls bound what a child spends and every provider request, command and MCP call has its own timeout. A child's worktree preparation is bounded to 30 minutes. A parent may still pass `timeout_seconds` (30–86,400), whose deadline counts those waits; reaching it initiates cancellation; bounded process cleanup and terminal worktree capture still retain ownership afterward. Terminal capture uses a separate 60-second budget after a bounded lease wait; an in-flight Git subprocess is joined before cancellation returns. Launching children requires a remaining parent continuation request. Budget exhaustion retains saved results and cannot claim a synthesis that did not occur.

Provider usage is attributed and deduplicated per app request; the last valid reported field is retained. Missing, malformed, negative or unrepresentable usage stays unknown. Public known subtotals use checked arithmetic within JavaScript's exact integer range; omitted contributions increase unknown-request counts. The backend emits parent, child and checked combined `totalUsage` rather than asking the UI to add large numbers. Raw usage frames remain intact. This provides no guessed tokenizer, token limit, monetary cost or gateway quota.

Terminal child reports are saved once to create-only, flushed root-owned output files. Durable receipts include exact child source head/hash, output hash/bytes and bounded UTF-8 previews (16 KiB each, 64 KiB per four-child delivery); the parent can page its own saved output without access to another session's private directory. Explicit wait returns genuine tool results. If the parent returns final text first, its live future joins children, records undelivered reports as labelled assistant/data context and makes a real synthesis request. Cancellation or known failure joins cleanup before root terminal publication. Unknown command/MCP/file effects, capture failures and post-dispatch outcome-persistence failures synchronously close group dispatch, cancel siblings and continuation, and pin precise inspection notices in the root while preserving child originals. Best-effort cancellation does not imply rollback.

Task inspection, saved results, raw provider/MCP history and each child's exact-byte checkpoint ledger are reachable through the parent, including historical delegation runs. Child sessions are not rows of the session list; a root row carries `childCount`, `GET_CHILD_SESSIONS` lists a root's children from its journal, and the rail nests them under it. `GET_SESSION_PARENT` tells a window that the chat it opened is a child: the composer is replaced by a read-only bar with the way back and Stop, and its cards answer through `ANSWER_NATIVE_TASK_PERMISSION`. A child has no writable composer, independent rename/delete/send, retry or manual compaction. Root checkpoint restore covers root-owned file edits; a child's ledger covers that child's edits. Commands and MCP effects remain outside checkpoint coverage, and there is no atomic tree restore. Verified child restore/recovery notices are mirrored and pinned in the root, including after compaction. Compaction source hashes use immutable root-recorded task references/outcomes/notices and remain compatible with earlier no-delegation summaries.

Restart observation reconciles durable evidence only. Nonterminal children become interrupted; a missing root receipt can be reconstructed from verified child terminal evidence without HTTP, tool or process execution. A subsequent explicit user send may include the latest eligible historical group of up to four verified known terminal reports as labelled assistant/data context, excluding already delivered or recovered receipt IDs. This is new-turn data recovery, with no old-turn synthesis or fake delivery. Unknown/corrupt/missing evidence remains inspection-required and fails closed. Root deletion closes admission with a durable tombstone, joins descendants, verifies reciprocal ownership before removing each child's session records and removes the root last; partial failure retains evidence and requires a repeated explicit Delete. Retained worktree packages are separate user files and survive deleting the chat.

These tasks are tied to the parent conversation's live ownership. A window only watches: closing the task panel, moving the window to another chat or opening a child chat does not cancel work, and a card that waits for an answer keeps waiting. The session registry asks the running turn (`LiveProcess::runs_unwatched`) before its 30-second cleanup and starts the countdown again while the turn, or a message waiting in the chat's queue, is still there; the chat's record goes from memory only after its work has ended with no window on it. Stop, deleting the chat and quitting the app still cancel and drain the tree (quitting leaves `interrupted`). A Claude Code chat keeps the old rule: its process is killed 30 seconds after the last window left. Waiting parents, queued children and cleanup remain unforceable updater reply work. They are not detached durable jobs.


## Delegation validation — 2026-10-28

The complete Rust workspace run passed **3,317 tests**, with **8 ignored**, no failures and clean workspace clippy. Final `desktop-lint` format/clippy checks passed. Post-review native checks passed **105 tests** with no failures and clean clippy. After a final narrow control-admission repair, native checks passed **106 tests**, with clean clippy and another successful `desktop-lint`; that last repair was verified with focused checks rather than a second full workspace run. The WebView full suite passed **4,620 tests** (6 skipped); final post-review focused task/usage checks passed **40 tests**, with type-check/ESLint clean. Logs are under `ignore/native-delegation-*.log`.

Barrier-controlled loopback HTTP fixtures verify actual independent child requests and a genuine parent synthesis containing both reports at global limits one and three, including simultaneous child model requests, exact child write/read/MCP permissions and raw-original reload. Other regressions cover queued ownership and FIFO resumption without replay, child concurrency caps, cancellation during the acceptance/enqueue window, pending permissions and next-turn ordering, panic cleanup, a tree that outlives every view, admission deadlines, request budgets, overlap leases, selected-child cancellation, partial deletion/tombstones, child checkpoint restore notice pinning and immutable source ranges.

Independent Astra review led to repairs for post-spawn command/capture failures and missing post-dispatch outcome persistence; suspended root resume-ticket cancellation; guarded historical reconciliation racing live root activation; and overflow/inexact provider usage. Deterministic regressions hold cleanup or unrelated capacity to prove unsafe dispatch stops and termination does not wait for an execution permit, pause a GET across new root/child activation to verify the journal stays unchanged, inject capture persistence failures, and exercise huge usage through actual cleanup. Capture timeout also preserves already-consumed join results instead of polling a finished task twice. Restart tests copy terminal evidence once without HTTP and introduce verified undelivered historical results only after a new explicit send, as assistant/data context.

The final control-admission regression sends invalid wait/cancel/launch calls before a valid first task, delays that valid response by two seconds, and verifies a fresh group deadline. A no-child variant produces no delegation lifecycle/history events. Rejected controls cannot create an empty group or consume its deadline.

The first broad run stopped on an old checkpoint assertion that expected the absence of a tool result after fatal receipt failure. It now requires the durable unknown result and no subsequent tool/provider dispatch; the complete rerun above passed. Earlier compaction fixtures continue validating original no-delegation source hashes. All work used Windows, temporary homes/workspaces, dummy credentials and local mock gateways/MCP servers. Unix behavior, power-loss durability, live office gateway and arbitrary third-party MCP compatibility were not established. No installer, commit, push or real service request was used.

## Bringing a child's result in, and answering for a task

`apply_task_result` is an ordinary approval-gated mutation of the root (`native/apply.rs`, `Action::TaskApply`). It takes a task of any run of the chat, requires a terminal, certain task whose saved manifest is ready, and plans every write against the source file as it is now: a conflict refuses the whole call with the files named, and a task with no changes returns `no_changes` without a card. The card (`preview.files` with `beforeText`/`afterText`, capped at 256 KiB, `textOmitted` past that) is what the user approves; the writes go through the same checkpointed path as the task panel's Apply. It is refused in plan mode and counts as an edit for the session's edit grant. The worktree stays retained.

A child's card takes `session`, recorded under the child's own session id and worktree roots through the ordinary grant path: **Allow for this task** cannot reach the root or a sibling. There are no prefix rules for a child.

## Continuing a task

A task has one run, one worktree and one result, and a finished task's folder and result stay as they were. `follow_up_task` (below) goes on with a child's conversation; `delegate_task` with `continue_from` starts a new child from the earlier task's verified saved changes (`NativeRuntime::prepare_continuation`, `apply::carry_over`). The earlier task must be terminal, certain and of this chat, of any run. Conflicts against the source are refused at launch, before a child is spent. After its worktree is prepared and before its first request, the app writes those changes into the worktree: a file already at the result is skipped, and one at neither version fails the child. The baseline stays the source, so the new child's result includes the earlier changes, the paths are added to its capture so that ignored ones are not lost, and applying it brings in the whole chain. Its brief carries the earlier report as data, and its task records `continuedFrom`. The parent model decides when to continue, from the result it reads; nothing restarts on its own, because a child the user stopped must stay stopped.

`follow_up_task` sends one more message to a finished child, in the conversation it already has. It starts a new task of the same child: same session and journal, a new `taskId` and `childRunId`, `continuedFrom` naming the task before it, the child's title and agent, and limits of its own. `task_id` may name any task of the child; the app goes on from the most recent one (`latest_child_task`), which must be terminal, certain and of this chat, of any run. `metadata.json` keeps the first task's immutable `delegation` and adds one record per later task under `followUps`; `verify_native_task` checks each task against its own record (`Store::task_delegation`). The rail still shows one child row, with the latest task's state and the first task's `createdAt`, and deleting the parent removes the child once. The result text is the last assistant message of that task's own run. A child with a worktree goes on in a new worktree that goes through `prepare_continuation` and `carry_over` as above, so conflicts refuse the message before anything starts, and its seed says the folder changed. Each worktree answers only for its own mutations in the child's checkpoints.

## Read-only children

A child launched with `read_only`, one whose agent file says so, or one started while the root is in plan mode has no worktree unless it goes on from saved changes (`continue_from`, or a follow-up of a child that had one). It runs in plan mode in the root's own canonical folders (`root` narrows them to one), so it needs no Git; `canonicalRoots` in its metadata are those folders, and its task has no `workspace`. Reading the real folders is what makes this cheap, and it means such a child also reads ignored files, which a worktree copy leaves out; the root can read those too.

The same rule that holds the root chat to reading holds the child, and `a_read_only_child_reads_the_parents_folder_outside_git_and_cannot_change_it` pins it: the catalogue has no write, edit, patch, command, process, delegation or MCP tool, a call to any of them anyway is refused and nothing changes, and `read_file` works. `apply_task_result` and `continue_from` on such a task are refused with a pointer to `follow_up_task`. Its `changes` are `unavailable`, with no inspection required.

## Bundled skills

`native/skills.rs` holds the skills the app ships (`native/bundled/<name>/SKILL.md`, compiled in). They merge into the list, the prompt and `read_skill` with `bundled: true`, follow `native-skills.json` like any other, and a folder of the same name in `~/.ai-bridge/skills/` replaces one. Nothing is written into the user's folder. Every enabled skill, the user's and the app's, reaches every harness: `GET_NATIVE_COMMANDS` lists them under `skills` as `/` commands whose body is the skill's text, which the palette offers on every harness, and a Claude Code launch adds `--plugin-dir ~/.ai-bridge/claude-plugin`, a folder the core writes when its text changes (`claude plugin validate` passes on it). Each copy there keeps only the name, the description and the instructions, because other frontmatter (`allowed-tools`, `hooks`) would add authority on Claude Code that a skill has nowhere else. A chat already running sees a new skill at its next launch. No documented way of giving OpenCode or DeepSeek a skill was verified, so they have the command only.

## Bundled agents

`native/agents.rs` holds the agents the app ships (`native/bundled/agents/<name>.md`, compiled in), in the same frontmatter format as the user's files: seven for GIS development work, `gis-crs-reviewer` (the only `read_only: true` one), `gis-data-engineer`, `gis-remote-sensing`, `gis-spatial-analyst`, `gis-web-mapping`, `postgis-specialist` and `qgis-plugin-developer`. None sets `tools`, so a child keeps the tools it has. They are listed after the user's files and the plugins' agents, and only under a name neither of them uses, so a file `~/.ai-bridge/agents/<name>.md` replaces one (`bundled: false` in `GET_NATIVE_AGENTS`). They follow `native-agents.json` like any other, and `SET_NATIVE_AGENT_ENABLED` accepts their names; nothing is written into `agents/`. Coming last, they are also the first left out when the 8 KiB budget of names and descriptions is full, and a notice names them without a `.md`. Their descriptions together take about 1.7 KiB of it; a test keeps them under a quarter.

Because they exist on every install, `delegate_task` of a root turn now carries the `agent` enum for everyone; the plain schema of `delegation::definitions` is sent only when every agent is off. Tests about the user's files and plugins build `Agents` with `without_bundled()`. Not verified: a real model choosing between them, and the panel in the running app.

## Goals

`native/goal.rs`. `goal_set` and `goal_updated` are app-owned journal events; the goal is a fold of them (`goal::current`), so it survives a restart. A fork copies those before its cut, and when that leaves the goal active it adds one `goal_updated` pausing it (`goal::branched_event`), because a branch starts nothing by itself; a fork cut before `goal_set` has no goal. A send carrying `goal` emits `goal_set` after `turn_started`. While active, each root request gets one system message naming the condition. After a root turn ends and its group has joined, `goal_after_turn` decides, before the turn's task is released:

- cancelled, failed, plan mode or a blocked prompt: paused, with the reason. A failure that `provider::outage` recognizes (connection failure, a retryable status, an asked-for wait, an overloaded frame, a broken stream) instead sets status `waiting` and arms a timer;
- otherwise one request with purpose `goal_check`, on the chat's own model, with no tools, asking for `{status: met|not_met|blocked, reason}`. Met achieves and blocked pauses. An unreadable answer is asked once more and then counts as not met, so it is never success and never ends the work. A request that fails after the provider's own retries pauses, or waits when it is an outage;
- not met: a new turn, or a turn already queued goes first and the goal goes on after it.

There is no limit on turns (20 before 2026-11-01): the count is shown, never compared. What ends an impossible goal is the check calling repeated turns without anything new blocked, or the user. Older journals' `maxTurns` is ignored and their `exhausted` status still folds, shows and resumes.

A `waiting` goal counts as working: its system message stays on and a turn the user sends goes on with it. The timer (`goal_outages`, 30 s doubling to 10 minutes, or the provider's own longer `Retry-After`) sets the goal active and starts a turn with the turn's mode, unless the goal is no longer waiting, the chat is gone, or a turn is running or queued, which ends in the same decision. A turn that reaches the provider, and any `UPDATE_NATIVE_GOAL`, ends the outage. Tries do not add to `turnsUsed`. The timer is in memory on purpose: a restart leaves `waiting` on the line until the user resumes, and nothing scans journals at startup.

The next turn is enqueued like a message, with `origin: "goal"` on its `turn_started`, which keeps it out of prompt history and draws it as a notice. If it never starts, a drop guard pauses the goal, so it cannot look active with nothing running. `UPDATE_NATIVE_GOAL` pauses, resumes or clears it through the live run's journal handle when one exists, and otherwise under the admission lock. Resuming with nothing running enqueues a turn. Children never see or start goals.

## Native delegated-task worktrees

**Implementation status, 2026-10-29:** delivered in the working tree and verified by the checks at the end of this section. No automatic apply, merge or prune is included; retained packages are removed only by the explicit cleanup described below. See [status report](../reports/2026-10-29-native-worktree-status.md) for the work and its evidence.

New native children use an app-owned detached Git worktree. The source must be one canonical checkout root with a valid local HEAD; ordinary root chats still work outside Git. In a chat with several workspace roots the child copies exactly one (`delegation::source_root`): the root `delegate_task` names, the earlier task's for `continue_from` (naming another is refused), otherwise the chat's own folder; a path that is not one of the chat's roots starts no child. The owner record then holds that one root, `canonicalRoots` still holds the chat's, and `apply_task_result` writes back to the copied root. A child never sees the other roots. Delegation fails with a reason for unsupported layouts instead of falling back to shared files. Existing task history without worktree metadata continues to describe the original shared workspace.

Preparation uses the hardened `SafeGit` path and the official `git worktree add --detach --no-checkout` command. It captures the union of HEAD/index paths and nonignored untracked files as exact current disk bytes, including staged and unstaged changes and tracked deletions. Source files, staging and branches are preserved. Untracked files excluded by repository `.gitignore`/`info/exclude` rules are not copied. SafeGit does not read global Git configuration, so global ignore rules do not apply and globally ignored files can be copied. Source staging distinctions are not recreated in the child index. The child baseline is the captured disk state, not HEAD, so inherited changes are not counted as the child's work. Unsupported links, paths, repository states, bounds or observed concurrent source changes stop preparation before a child model/tool request.

Snapshot and result capture are bounded to 20,000 paths, 32 MiB per file, 256 MiB of file data and 8 MiB of manifest data. Individual Git commands are bounded; child deadlines include preparation and human approval. Sparse/split or conflicted indexes, hidden index entries, submodules/nested repositories, symlinks/reparse points, unsupported path encodings and detected source changes fail explicitly. Saved review pages carry at most 100 entries or 32 KiB of exact file bytes.

Each retained package lives under `~/.ai-bridge/native-worktrees/<worktreeId>/`, separately from session journals. It contains ownership/preparation records, content-addressed exact baseline/result blobs, manifests and `tree/`. The child journal and checkpoint ledger keep the original project's Store identity; file access, command cwd and checkpoint targets use the prepared child tree. Built-in file operations refuse source/sibling/package-private paths and `.git` metadata. Exact approval remains necessary for every child effect. Every effect takes a lease of the effect lock, which holds some roots alone and shares others ([The effect lock](#the-effect-lock)). On Windows the command's own AppContainer and job isolate that process's files and network inside the approved scope, but worktree separation alone does not isolate Git refs: the linked source repository's Git metadata stays outside the grant and is unavailable. Other platforms' commands and all MCP calls are not sandboxed.

Preparation and terminal capture remain owned work within existing cancellation, deadlines, concurrency limits and updater drain. No child provider work begins before prepared evidence is durable. Finalization records child changes against the exact baseline before publishing the result or resuming parent synthesis. A capture failure remains inspection-required and stops unsafe continuation. The parent receives the saved result and an explicit statement that child changes remain separate and have not been applied to the source.

The task detail's Changes view pages saved file entries and exact before/after byte content, including binary and encoded files. It distinguishes copied source changes from child changes and shows retained paths and capture status. Folder actions resolve owned paths in the core and open through Host. Saved captures stay readable when the live worktree is changed or missing; a missing/invalid live tree disables live operations rather than erasing historical evidence. Child checkpoint restore targets the child tree and keeps its notice pinned in the parent.

Restart observation reads saved evidence without creating worktrees, recapturing files, retrying tools or calling a model. Interrupted preparation/capture remains visible. Completion, cancellation, errors and deleting the root chat all retain the worktree package. There is no automatic merge/apply, branch publication, worktree removal, prune or age-based cleanup; retained packages are removed only by the explicit cleanup described below. Reviewed application remains a separate design.

File copies and before/after identity checks detect observed source changes, but do not make an atomic snapshot against unrelated editors or external processes. Supported layouts, concrete limits and test evidence below describe this implementation; worktrees do not establish live gateway compatibility or extend command/MCP checkpoint coverage.

### The effect lock

Since 2026-11-03 a lease holds some canonical roots alone and shares others (`Effects::acquire(exclusive, shared)` in `native/workspace.rs`). Two shared leases on one root go together; anything held alone waits for every other lease that overlaps it; requests that conflict are served in the order they came, so a write is not starved by a stream of commands. A prepared child's roots are `[source, worktree, Git common directory]` and `workspace::child_scope` maps an action onto them:

| Action | Own worktree | Source | Git common |
|---|---|---|---|
| A child's file edit, patch, secret read, web fetch or search | alone | — | — |
| A child's command, background process or MCP call | alone | shared | shared |
| A child's Git write | alone | shared | alone |
| Preparing a worktree, capturing a result | alone | shared | alone |
| A root action, including `apply_task_result` | — | the chat's roots alone | — |

A root action holds the chat's own roots, so every child action but an edit, which shares the source, waits for it and it waits for them, and two root actions never overlap. One child edits while a sibling's long command runs: the stage-0 measurement of 19.9 s behind a 20 s command is now asserted under five seconds (`team_stage0_tests.rs`), while a new child's worktree and a result capture still wait for a running command. A child without a prepared worktree (read-only, or saved by an older release) holds its roots alone, as before. `workspace_tests` cover the order, the sharing and the table.

**Risk: commands are not sandboxed by default.** The command sandbox has been off by default since 2026-11-03 (`commandSandbox`, see [First delivery](#first-delivery)). A child's command starts in its own worktree, because a child turn's only root is the prepared tree and `cwd` must resolve inside it, but with the sandbox off nothing stops it from writing outside it: into the source project, into `.git`, anywhere the user can write. Since the lock split such a command can also run at the same time as a sibling's command, both holding the source and Git metadata shared. Before, only the Windows AppContainer stopped a write outside the worktree, and the single lock kept two commands from overlapping. Every command still needs its approval card unless the chat skips approvals; turning the sandbox on confines commands to their worktree again.

### Progress notes and reports

A delegated child has one tool of its own, `report_progress` (`delegation/report.rs`): `doing` (1–300 characters) and an optional `why` (up to 600), saved as the task's `progress` with its time and shown on the task's card. It is journaled like any tool call, runs the tool hooks, changes nothing and grants nothing; outside a child it is an error result. The child's seed asks for a final report under four headings (What changed, Why this approach, How it was verified, Risks and open questions). When a child's last answer lacks one, the loop emits `auto_continue` with reason `report` naming the missing sections and the child goes on, at most twice and only while the child has requests left; then the answer is taken as it is. The lead reads notes and reports as data.

### Merging task results

Since 2026-11-04 the lead can bring several finished tasks together before anything reaches the source (`native/merge.rs`). `merge_task_results {task_ids}` (1–16, root only, refused in plan mode, no card because it writes only a new retained package) reads each task's verified saved changes as `apply_task_result` does; a task that cannot be used is listed under `skipped` with the reason and the others go on, and all tasks must share one source that is one of the chat's roots. It prepares one more retained worktree with the child machinery (`create_intent` with the merge id as task id and the root session and run as owner, `preflight_effect_roots`, `prepare_with_preflight`), holding the Git common directory and the new tree alone and the source shared. Each task's changes go in, in the order given, against the merge tree as it is: already there, written when the file still equals the task's `before`, merged with `git merge-file --diff3 -L "merge worktree" -L "task start" -L "task <title>"` when all three sides are text (run without `-p` in the package's private `merge-scratch/`, the result read from the file so console decoding never touches it; exit 1–127 is the number of conflicts), and otherwise left with a reason (create/create, delete/change, change/delete, binary, the task's own per-file error, Git metadata). The result lists per task what went in, what was already there and the conflicts, each with `markers`.

The chat's `merge.json` in its session directory (schemaVersion 1, written atomically) holds the last merge: `mergeId`, `state` (`open`, `applied`), the run and call, `sourceCwd`, `tree`, the worktree intent and effect roots, `tasks`, `conflicts`, `skipped`, the paths the merge `written`, `replaced` (an open merge this one replaced, whose package stays), `createdAt` and `appliedAt`. A record that cannot be read, or one over 8 MiB, is no merge. While it is open its tree is one of the lead's roots: in the turn that merged through `Run.merge_root`, appended to every tool context, and in later root turns through `merge::lead_roots` at turn start, which also drops a retained-package root that is no longer the open merge (a goal's next turn carries the previous roots); the chat's own folder is never dropped. The lead resolves conflicts there with its ordinary file tools, cards and ledger.

`apply_task_result {merge_id}` (exactly one of `task_id`, `merge_id`) takes the Git lease of the merge package, removes its earlier `result.json` and captures the tree again with the written paths as extra evidence, refuses any changed file that still has a line starting `<<<<<<< merge worktree` or `||||||| task start`, and then goes through the same `plan()` as one task: the diff against the source as it is now, a source file that changed since the merge began is a conflict, the card carries `mergeId`, the `tasks` and the files (texts left out past 256 KiB), and the approved writes go through the checkpoint ledger. When every file is in, the record is marked `applied`; a record that cannot be saved then is named in the result as `recordError`, never a failed apply. A merge with nothing for the source is marked applied without a card. `GET_NATIVE_TASKS` returns the record as `merge` without the intent, effect roots and written paths, and the task board shows it. Not enforced: the lead may still edit the source directly while a merge is open, which the card then refuses as a conflict; a file only Git ignores that the lead wrote into the tree is not captured unless the merge wrote it. Covered by `merge::tests` and `merge_tests` (three children, an overlap resolved by the lead, a refusal while markers remain, the apply in the next turn).

### A plan of tasks

Since 2026-11-04 the lead can propose its tasks as one plan (`native/task_plan.rs`, user guide [132](../features/132-plan_of_tasks/en.md)). `propose_task_plan {goal, steps, max_parallel?}` is root only; a step is `{id, title, agent?, prompt, context?, scope?, read_only?, depends_on?, base?}` (`deny_unknown_fields`, 1–16 steps; a model that sends `steps` as a JSON string is repaired once). `check()` is the one validation for the model's plan, every edit on the card (`CHECK_NATIVE_TASK_PLAN`) and the approved plan: trimmed texts within their limits, unique ids of `[A-Za-z0-9_-]`, an enabled agent (a read-only agent makes the step read-only, and plan mode makes every step read-only), scope globs relative to the project (backslashes become `/`, a leading `./` goes, absolute paths, `:` and `..` are refused), dependencies that exist and are not the step itself, a `base` that is `source` or one of the step's dependencies and not a read-only step, no cycle, and `max_parallel` within 1 and the run's **Child agents at once**. Two writing steps that are not ordered by their dependencies and whose scopes share a literal prefix (an empty scope shares everything) are a `{"kind":"scope","steps":[a,b]}` warning, not an error. A plan that fails is the tool's `not_started` result and no card opens.

The card is a `permission_requested` with the preview `{tool, title: goal, plan, warnings, agents, parallelLimit}`; the core keeps the rules it was checked against per request (`task_plans`), so a generic approval of that request is refused and the only approval is `TOOL_RESPONSE` with the `plan` (`answer_task_plan`), checked again with `from_user`. `task_plan_proposed` and `task_plan_approved {plan, warnings, edited}` are separate journal records. A step the user locked (`locked`, which only the card sets; a model's `locked` is dropped) must come back in every later plan of the chat exactly as the last `task_plan_approved` had it, or that plan is refused.

`run_task_plan` runs inside `Group::parked`, so the lead is parked (status `waiting`, no requests) while the children run under the group's own limit: each pass launches the ready steps in plan order up to `max_parallel` through the same `Group::launch` as `delegate_task` (call id `<call>:<step>`, the step's scope written into its context, `continue_from` the base step's task), journals `task_plan_step_started` and `task_plan_step_skipped` (a dependency that did not start or did not complete, or a launch error), and sleeps 15 ms while a step is unfinished. When nothing is left it joins the started tasks, journals `task_plan_finished` and returns `{status: "finished", goal, steps, results, next}`: `next` names `merge_task_results` with the completed steps that left changes and that no later step continued from, `apply_task_result` when there is one, or reading the reports when there is none. The reports also reach the lead as `delegation_results` mode `tool`.

Nobody there to approve: a goal run with no window subscribed gets no card, an `unattended_decline` record and a result telling the lead to launch the tasks itself with `delegate_task` in the plan's order; a card whose window stays away for the question's grace period during a goal is withdrawn the same way (`window_gone`); a headless run's automatic decline maps to the same answer with "runs from a console". Outside a goal the card waits like any approval. Not enforced: a step's scope is guidance in the child's context, not a sandbox; overlaps surface at the merge. Covered by `task_plan::tests` (normalization, warnings, wrong plans, locks, plan mode, the scope note) and `task_plan_tests` (five steps with an edited, locked plan, two at a time, a failed step and the one skipped after it, a continuation that sees the earlier step's file, the `next` hint, the lock in the next turn, a goal with no window, a console run, a wrong plan).

### Team templates

Since 2026-11-04 the user can keep team templates (`native/teams.rs`, user guide [133](../features/133-team_templates/en.md)): `~/.ai-bridge/native-team-templates.json`, global only and never read from a project, `{schemaVersion: 1, templates}` with each template's `id`, `name` (unique without regard to case), `description`, `agents` (at most 16), optional `maxParallel` (1–8) and `plan`, a skeleton in the `Plan` shape of `propose_task_plan` without its own `max_parallel` and with every `locked` false, and `createdAt`/`updatedAt`; at most 50. `GET_NATIVE_TEAM_TEMPLATES`, `CREATE_NATIVE_TEAM_TEMPLATE`, `UPDATE_NATIVE_TEAM_TEMPLATE` and `DELETE_NATIVE_TEAM_TEMPLATE` read and write it; a save checks the agents against the enabled ones (`plan_rules`) and the skeleton with the same `task_plan::check` as a plan, and refuses a skeleton step whose agent is not one of the template's. Reading is strict: a file this version cannot use (unreadable, over 1 MiB, another `schemaVersion`, a template or skeleton that does not parse) offers no templates with a notice, refuses a delete and a message's team, and is replaced only by the user's next save, which first copies it to `native-team-templates.json.bad` and refuses to save when that copy fails.

A message carries a template as the attachment `{type: "team", id}`. `validate_attachments` allows one; `admit_native` and the turn's start both resolve it (`resolve_team_attachments`), so a template that is gone refuses the send before its acknowledgement; the journal's `turn_started` keeps the resolved snapshot `{type, id, name, agents, unavailable, maxParallel?, plan?}`, where `unavailable` names the template's agents (and the skeleton's) that are not enabled now and `maxParallel` is held within today's Child agents at once, so a later edit of the template does not change an earlier message. `user_content` turns the snapshot into one text block after the message, `<team template="…">`, that says it is the user's choice and not a permission, lists the agents and the ones to leave out, the number at once and the skeleton for `propose_task_plan`. The resulting plan is checked and shown on its card like any other; nothing in a template reaches an approval, the sandbox or a hook. A fork or an export carries the snapshot as part of the record; it has no stored file. Covered by `teams::tests` (save, update, rename clash, delete, enabled agents only, a skeleton in a circle or with a foreign agent, the limits, an unreadable file kept aside, the snapshot and its text) and `task_plan_tests::a_team_template_reaches_the_lead_as_the_users_choice_and_a_gone_one_refuses_the_send`.

## Retained task data cleanup

Retained child worktree packages are the only native data that survives deleting its chat; checkpoint blobs, restore records and saved tool outputs stay inside the session directory and go with **Delete chat**. Settings → Advanced → **Retained task files** lists the packages read-only with their source project, preparation time, size on disk, whether a saved result exists, and an `invalid` state when the ownership record is missing or does not match the folder. A link or reparse point in the retention root is never listed.

Nothing is deleted automatically: there is no age, size or quota rule. The user selects exact packages, sees the selected count and total bytes, and confirms a second destructive prompt that states the whole effect. `DELETE_NATIVE_RETENTION` accepts one `worktreeId`, parses it as a UUID, checks every ancestor as a real directory, and requires the canonical parent to be the app's `native-worktrees` root; a mismatched path, link or non-directory is refused. A package whose child session still has a queued or running native task is refused until that work stops. The action permanently removes the worktree copy, baseline/result manifests and saved change blobs; the source project, chat history and everything outside the retained folder are untouched. The source repository's Git worktree registration is not modified and can be pruned by the repository's own tooling. There is no "delete all" and no automatic prompt.

## Worktree validation — 2026-10-29

The complete Rust workspace run passed **3,333 tests**, with **8 ignored**, no failures and clean workspace clippy. Final `desktop-lint` format/clippy checks passed. The focused delegation suite passed **21 tests**, and the worktree service suite passed **9 tests**; process-heavy fixtures are serialized so one fixture's real Git work does not compete with another's. The WebView suite passed **4,632 tests** (6 skipped) and type-check/ESLint passed. Logs are under `ignore/native-worktree-*.log`.

Deterministic fixtures with temporary homes, repositories and local mock gateways/MCP servers cover exact dirty baselines (staged and unstaged bytes, staged additions and deletions, untracked, tracked-now-ignored, BOM/UTF-16/CRLF/binary, executable mode) with unchanged source HEAD/index/bytes; distinct trees for two children; hooks, filter, textconv, fsmonitor, global-config and planted-git-executable traps; unsupported layouts and paths failing before any child request; source, sibling, `.git` and package-private path refusal; conservative source and common-directory effect leases; approved child write/read/command/MCP flows; baseline-relative capture of added, deleted, modified, mode-only, binary and empty files including child staging, commits and changed ignore rules; exact before/after paging; unsafe-barrier latching after capture or receipt failure; cancellation and panic joins; restart without Git/model/tool work; and root deletion that keeps the retained packages.

The full-run failure that stopped the previous session was this regression's post-approval wait. In the limit-one iteration that wait also covers the still-queued second child's complete preparation and capture, so a 15-second budget was too small under load; it now uses the same 60-second preparation class as the other preparation waits, while completion is still proved by task status, limiter and group state rather than the timer. An isolated run of the test took 38.8 seconds.

Independent review reported no remaining concrete correctness blocker. These checks used Windows, temporary homes/workspaces and mock services; Unix execution, power-loss durability, live-gateway compatibility, installer behavior and filesystem-wide atomic snapshots were not established. No commit, push, installer or real service call was made.

## Fork validation  2026-10-29

The complete Rust workspace run passed **3,341 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused fork run passed **9 tests** — six core branch tests, two IPC handler tests and the existing CLI fork regression: exact prefix cut and session-identity rewrite, provider-original preservation, unchanged source journal bytes and continued appends on both sides, unknown/first-record/missing-session/active-operation/delegated-child refusals, saved-output relocation with exact bytes and missing/escaping failures, delegated-record and compaction exclusion, and the handler ACK with its `SESSIONS_UPDATED` upsert. The WebView suite passed **4,632 tests** (6 skipped); focused send-menu checks passed **15 tests**, and type-check/ESLint passed. Logs are under `ignore/native-rewind-*.log`.

The fixtures use temporary homes and projects and the real journal validator. They establish the recorded contract against the app-owned store; live-gateway compatibility, POSIX filesystem behavior and crash consistency of the final rename on other filesystems were not exercised. A transient failure in an unrelated logging test (a shared tracing subscriber under parallel load) did not recur when run alone or in the final full run.

Limits delivered with this stage: there is no destructive in-place conversation truncation (a fork keeps the source suffix), the combined fork-and-file-restore action stays hidden for native, a branch keeps a source chat's compaction summaries only when it copies no delegated-task records, a summarized prefix keeps its saved-output paths pointing at the source chat, and the sidebar does not draw branch lineage. No commit, push, installer or real service call was made.

## Command evidence validation  2026-10-29

The complete Rust workspace run passed **3,342 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused checkpoint suite passed **20 tests**, including a turn with one successful and one unknown command that reports `commandCount: 2`, ordered command outcomes, the inspection flag and the unchanged exclusion flag. The WebView suite passed **4,632 tests** (6 skipped); the focused checkpoint dialog passed **9 tests**, including the command count, the exact limit text and the unknown-outcome warning, and type-check/ESLint passed. Logs are under `ignore/native-shell-checkpoint-*.log`.

The tests use temporary homes/workspaces and the real journal/ledger code. They establish the recorded evidence and the UI copy; they do not establish live-gateway behavior, POSIX semantics or any file-effect coverage for commands, which remains explicitly outside this ledger. Command effects are observed only as recorded intents/results; no workspace scan, byte snapshot or replay is performed for them.

## Automatic compaction validation  2026-10-29

The complete Rust workspace run passed **3,346 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused compaction/overflow set passed **33 tests** and the provider classifier **1 test**: exact marker classification, a real HTTP 400 overflow followed by one tool-free summary request, a committed automatic compaction with `trigger:"automatic"`, and a retried chat request whose body contains the summary; a failed summary request leaving `compaction_started` plus a failed terminal record with no commit and a later turn succeeding; and a generic 400 producing one request with no compaction records. The WebView suite passed **4,633 tests** (6 skipped); the automatic notice check passed **2 tests**, and type-check/ESLint passed. Logs are under `ignore/native-auto-compaction-*.log`.

Limits: automatic compaction is attempted only after a provider refusal whose text matches the known markers; there is no proactive or percentage-based trigger, no child/session auto-compaction, no attempt in a turn that started a delegation group, and no automatic retry after a failed attempt. The fixtures use a loopback mock gateway; live gateway error bodies, in-stream overflow variants beyond the classifier, POSIX behavior and power-loss durability were not exercised. No commit, push, installer or real service call was made.

## Retention validation  2026-10-29

The complete Rust workspace run passed **3,349 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused retention checks passed **3 tests**: a prepared package is listed with its source, size and preparation time, a captured result flips it to `ready`, deleting it removes only that package and leaves the source working tree intact; an unreadable ownership record stays visible as `invalid`, deleting it explicitly works, and a symlinked entry is neither listed nor deleted; the IPC test lists a package, deletes it on request and answers the second deletion with an error. The WebView suite passed **4,635 tests** (6 skipped); the retained-files dialog passed **2 tests** (selection, second confirmation, request payload, reload and failure reporting), and type-check/ESLint passed. Logs are under `ignore/native-retention-*.log`.

The tests use temporary homes and, for the package fixture, a real temporary Git repository. They establish the explicit list/delete contract and path refusals on Windows; POSIX symlink behavior, power-loss durability and concurrent external modification of the retention root were not exercised. No commit, push, installer or real service call was made.

## History index validation  2026-10-29

The complete Rust workspace run passed **3,352 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused store suite passed **7 tests**, three of them new: the sidecar is created with the exact session, length and tail hash and the correct title/count/timestamps; a sentinel message count written into the sidecar is what the list returns while the journal is unchanged, which proves the fast path; an append refreshes the sidecar; a corrupt sidecar is ignored, the journal is re-read and the sidecar repaired; a journal append made without the sidecar update is detected by the length/tail check and repaired; a torn tail is still listed with `historyError` and a title; and a live `title.txt` wins over the cached title after both an on-disk edit and a native rename.

No WebView file changed in this stage, so its suites were not rerun. The tests use Windows temporary directories; POSIX behavior, power-loss durability of the sidecar write, and a same-length same-tail rewrite outside the app's append-only discipline are not covered. No commit, push, installer or real service call was made.

## MCP resources validation  2026-10-29

The complete Rust workspace run passed **3,354 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. Focused MCP checks covered the nine existing tests plus two new resource regressions. The resource test drives a real loopback MCP server that advertises the resource capability: discovery pages two `resources/list` pages and retains three resources plus their originals; the toolset exposes `list_mcp_resources` and `read_mcp_resource`; the model's list call returns the catalogue with no server call; the read requires approval (no `resources/read` before it), then exactly one `resources/read` returns text and a base64 blob; the model projection contains the text and an `image/png` descriptor but never the blob; the complete `resources/read` original reloads from the journal; and a denied read never contacts the server (`not_started`, no uncertain notice). The WebView suite passed **4,637 tests** (6 skipped); the permission preview and settings-card checks passed **11 focused tests**, and type-check/ESLint passed. Logs are under `ignore/native-mcp-resources-*.log`.

Limits: resources exist only from the retained discovery catalogue; OAuth, prompts, sampling, elicitation/tasks, resource subscriptions/templates and binary model input are not part of this stage. A resource catalogue error is shown on the server card and never takes the tools down. A lost/malformed/oversized/timed-out read is `unknown` and is never replayed. The fixtures use Windows temporary homes, loopback HTTP and a local mock provider; POSIX behavior, live gateway/vendor servers and real OAuth-protected endpoints were not exercised. No commit, push, installer or real service call was made.

## MCP prompts validation  2026-10-29

The complete Rust workspace run passed **3,355 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. Focused MCP checks passed **10 tests**, including the new prompts regression: a real loopback server advertises the prompt capability and returns two `prompts/list` pages (three prompts, one with a required argument) whose originals are retained; `NativeMcp::prompts` lists the catalogue without a connection; a missing required argument, an undeclared argument and a non-string value are rejected before any `prompts/get`; a valid get opens exactly one connection, returns only the text message, counts the image block as excluded, reports the exact text bytes, and an unknown prompt is refused without a call. The WebView suite passed **4,640 tests** (6 skipped); the focused prompt-picker and MCP-card checks passed **13 tests**, and type-check/ESLint passed. The picker loads only when opened, blocks insertion until required fields are filled, sends exactly the non-empty declared arguments, appends the returned text through the existing composer insertion path, and shows empty/error states; the server card shows the retained prompt catalogue or `promptsError`. Logs are under `ignore/native-mcp-prompts-*.log`.

Limits: prompts are user-invoked only; no model prompt tool, no server-initiated prompts, no prompt response journal/cache (the retrieval is a transient read with no effects), no binary prompt content in the draft and no OAuth-protected servers. Fixtures use Windows temporary homes, loopback HTTP and a local mock provider; POSIX behavior, live vendor servers and OAuth were not exercised. No commit, push, installer or real service call was made.

## MCP OAuth validation  2026-10-29

The complete Rust workspace run passed **3,358 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused OAuth checks passed **3 tests**: PKCE/state shape, URL safety and token-store binding to the exact server revision/resource, plus a real loopback flow against a mock MCP endpoint and authorization server  the first discovery answers 401 and reports `needs-auth`; sign-in performs one dynamic public-client registration; the opened authorization URL carries an S256 challenge, state and loopback redirect; one simulated browser callback exchanges the code; the token is stored and the next discovery sends `Authorization: Bearer `; the public server object contains no token or refresh token; an expired token is refreshed to a new bearer; and cancelling a pending flow resolves to an error and closes the listener. The WebView suite passed **4,641 tests** (6 skipped); the focused MCP card checks passed **11 tests**, including the `needs-auth` Sign in button, the waiting state, the exact authentication payload/timeout and the Cancel request; type-check/ESLint passed. Logs are under `ignore/native-mcp-oauth-*.log`.

Limits: OAuth applies only to HTTP/SSE servers; there is no device-code or client-credentials grant, no mid-turn re-authentication and no token sharing across server revisions. The fixture uses a loopback mock authorization server and Windows temporary directories; real vendor authorization servers, browser behavior, POSIX file permissions and power-loss durability were not exercised. Tokens are never included in errors, journals, logs or the public server object. No commit, push, installer or real service call was made.

## MCP sampling validation — 2026-10-29

The complete Rust workspace run passed **3,365 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The focused sampling checks passed **7 tests**: two parser tests (text conversion, the 4096 clamp, refusal of context export, nontext content, invalid roles, message and request-size bounds) and five real stdio end-to-end cases against a mock provider. The end-to-end cases cover approve (exactly one provider request with the approved system prompt, messages, no tools and `max_tokens: 4096`; the server receives `sampled-ok`; the `mcp_sampling` record carries the unclamped original request, provider request id, usage, response hash/size and the next chat request contains no assistant sampling message), deny (no provider request; the server receives a JSON-RPC error), `includeContext:"thisServer"`/image refusal (no approval and no provider request), provider HTTP 500 (one failed record, an error to the server, no retry) and turn cancellation (a cancelled record and no second provider request). The WebView suite passed **4,642 tests** (6 skipped); the focused permission-preview checks passed **2 tests**, including the exact server/revision, provider model, system prompt, messages, context rule and billing warning; type-check/ESLint passed. Logs are under `ignore/native-mcp-sampling-*.log`.

Limits: stdio only; HTTP/SSE server-initiated requests, streaming partial text, tool use inside sampling, model preferences, `stopSequences`, sampling context export and sampling outside a chat turn are not supported. The child-run and plan-mode refusal branches are enforced in the handler but were not exercised by a separate end-to-end test; child runs are created only through the delegation fixture, and plan mode opens no MCP connections. Fixtures use Windows temporary homes, PowerShell/sh stdio servers, loopback HTTP and a local mock provider; POSIX process behavior, real vendor MCP servers and live gateways were not exercised. No commit, push, installer or real service call was made.

## Harness resilience, prompt and navigation validation — 2026-10-30

The complete Rust workspace run passed **3,376 tests**, with **8 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The new end-to-end checks cover a 429 before the stream (one `provider_retry` event, the same request retried, a completed turn), invalid JSON arguments and an unknown tool returned as `isError` results while the journal keeps the raw call and the next provider request sends `{}`, text-only and tool-call `finish_reason:"length"` (partial text or a refused cut call), budget exhaustion (`turn_ended {status:"budget_exhausted"}`), and a command timeout returned to the model with `inspectionRequired` instead of ending the turn. Parser tests cover `Retry-After`, body waits, capped backoff, project-rule bounds/symlink skipping, `.gitignore` walking, glob/regex/case-insensitive search and the read-only Git tools. The WebView suite passed **4,643 tests** (6 skipped); the focused projection and settings checks passed **4 tests**; type-check/ESLint passed.

N0 was not run: `ignore/native-probe.mjs` is ready for the office gateway and must still establish streaming/parallel tool calls, argument-delta shape, `reasoning_content` echo requirements, the 429 body and `Retry-After`, the overflow text, image input and the context limit. Until that table exists, live gateway compatibility is unproven. The fixtures use Windows temporary directories, loopback HTTP and a local mock provider; POSIX behavior and the office gateway were not exercised. No commit, push, installer or real service call was made.

## Plan, budget, image and live-eval validation — 2026-10-30

The complete Rust workspace run passed **3,391 tests**, with **9 ignored**, no failures and clean workspace clippy; `desktop-lint` passed. The nine ignored tests are the existing platform/paid-service cases plus the N7 live-gateway scenario runner. Focused end-to-end checks cover `update_plan` (journal event, no approval, tool result), exact command, file-edit and Git-metadata-refusal session grants across turns, image attachments saved by SHA-256 with only path/hash metadata in the journal and read back as OpenAI `image_url` content (with a flag-off placeholder path), proactive compaction at the configured threshold with `trigger:"threshold"`, the 128k/50k no-compaction arithmetic, Git textconv and workspace `.git` redirect traps, the timeout-turn compaction case, plus the N1–N3 checks. The WebView suite passed **4,645 tests** (6 skipped); the focused plan, approval, projection and provider-settings checks passed; type-check/ESLint passed.

Limits: the N7 runner has not been run against the office gateway; it needs `NATIVE_EVAL_ENDPOINT`, `NATIVE_EVAL_MODEL` and `NATIVE_EVAL_API_KEY`, and its report is observational rather than deterministic. Session grants are per running app conversation and exact; there is no wildcard, prefix or cross-session grant, the roots at grant time must still match, `.git` writes always ask again, and sampling remains per-request. Git tools require the repository root to be the exact workspace root, so a package inside a monorepo loses them; a genuine linked worktree or submodule is accepted only when its metadata back-references the workspace `.git`. Image input depends on the model/gateway and is opt-in; file and folder attachments are refused, compaction replaces images with text placeholders, and a fork copies the referenced image files. Proactive compaction needs a known window (the user setting or a learned overflow limit); an unknown window keeps reactive behavior, and only the last chat usage after the last compaction is restored on reload. The hardlink caveat on the edit grant is mitigated on Unix and not checkable with the stable Windows API used here. The fixtures use Windows temporary directories, loopback HTTP and a local mock provider; POSIX behavior and the office gateway were not exercised. No commit, push, installer or real service call was made.

## Harness baseline — 2026-10-30

Source: `94a5a22` plus the W1/W2/W4 change set from [HARNESS_REVIEW_AND_WORK_PLAN_2026-10-30_TR.md](../reports/HARNESS_REVIEW_AND_WORK_PLAN_2026-10-30_TR.md). Native remains the primary in-process runtime; the Claude Code CLI and the ACP harnesses remain optional adapters. This baseline does not change any existing chat's recorded runtime, a saved harness preference, the `~/.ai-bridge` path, the application identifier or the updater contract.

### Guaranteed, limited and proposed

| Kind | State |
|---|---|
| Guaranteed | One MCP sampling approval authorizes at most one provider request, including 400, 429, 500 and connection failures; normal chat keeps its bounded retries. Permission, approval and sampling intent are durable before dispatch, and unknown outcomes are never replayed automatically. Journals keep every raw provider/MCP frame and every app-owned envelope. Native chats keep exact file checkpoints, fork, manual/automatic compaction and stop. |
| Known limits | Windows shell commands are AppContainer-scoped but this is not a virtual machine: Windows' own readable resources, the container's private profile storage and anything granted to all application packages remain reachable, and the user profile toolchain is granted read/execute only as named in the approval. A user may allow network for one exact command, which is reach for that whole process tree, including anything it downloads and runs. User-created command prefix rules only cover one fully resolved simple command bound to their shell, project and environment; anything that chains, redirects or substitutes always asks, a broken rules file disables all rules, and no rule ever starts a background process. Other platforms' shell commands, Windows commands while the user has turned the sandbox off, and all MCP servers are not OS-sandboxed. A worktree is not a security boundary. A commit runs no repository hook, including one the user expected, and is never signed; `git_switch` refuses while uncommitted changes exist; files and branches that need a Git filter are refused (use a terminal); there is no staging of deleted paths outside those listed and no push/reset/rebase/force/config. `web_fetch` reads one text-like public URL, cannot use a proxy, and refuses a host that resolves to any private answer; only IPv6 global unicast (2000::/3, minus Teredo, documentation and 6to4) is eligible. `web_search` sends one query to the chosen provider (Serper, Exa, Tavily or the user's SearXNG) and, when the user set one, to a fallback provider; it reads the top five pages from this computer or through the chosen service and ranks their passages locally or through the chosen service, all named on the approval card; keys go in headers only. A fetch or a search from a delegated child is not delivered. A task-result apply and a review revert accept text up to 2 MiB per file and 8 MiB per result; binary changes are neither previewed nor applied. Native search scans journals and does not index attachment contents. The `anthropic_messages` protocol has never been run against the real Anthropic service (only scripted local SSE); model discovery needs a documented list path derived from the endpoint; there is no automatic provider fallback; a chat whose saved profile was deleted refuses to send until a model is picked. Images are opt-in and model-dependent. Background processes are supervised in memory only: at most four per chat, killed on stop chat, delete chat and app quit, never promised to survive a restart, and a Windows AppContainer process cannot be reached over loopback from a normal browser. Nested delegation is not delivered. The live-eval runner needs an external gateway and is observational. The session-list index is a rebuildable cache, not the record. |
| Proposed, not shipped | The W3 live gateway matrix, W5 project-rule scoping (delivered) and W8 product expansions. W6's long-running processes are delivered as the supervised `start_process` tool; a detached job that survives a restart is not. None of the remaining items is implied by this baseline. |

### Native and CLI adapters

| Area | Native | Claude CLI | ACP adapters (OpenCode, DeepSeek) |
|---|---|---|---|
| Streaming, stop, history | App-owned | CLI-owned | ACP bridge, Claude-style stream |
| Exact approval and durable intent | App-owned | CLI-owned prompts; policy in the CLI | CLI/ACP-owned |
| File checkpoints and restore | Yes, with command evidence | No app contract | No app contract |
| Git writes | Four exact-approval tools; no push/reset/rebase/force/config | CLI-owned | No app contract |
| Web fetch and search | One public URL with a pinned address, and one query to a closed provider list; both untrusted text | CLI/MCP-owned | ACP/MCP-owned |
| Native conversation search | Journal scan, bounded and cancellable | CLI transcript search | No app contract |
| Text-file attachments | Path/hash journaled, delimited in the prompt | Model/CLI-dependent | ACP-owned |
| Fork / rewind | Native fork; source untouched | CLI fork/rewind | No app contract |
| Compaction | Manual, automatic and threshold | CLI-owned | CLI/ACP-owned |
| MCP | Inert global config, per-call approval | `claude mcp`-owned | ACP-owned |
| Delegation | One level, retained worktrees | No app contract | No app contract |
| Image input | On unless turned off; path/hash journaled | Model/gateway-dependent | ACP-owned |
| Per-chat model switch | Yes, profile + model per chat | Inherited from the CLI | Inherited |
| Runtime of an existing chat | Stored; never migrated | Stored | Stored |

### Verification — 2026-10-30

- Complete Rust workspace: **3,397 passed / 9 ignored / 0 failed**, workspace clippy clean. Complete WebView suite: **4,645 passed / 11 skipped** (the 11 are the existing platform/paid-service cases plus the 5 opt-in native benchmarks), type-check and ESLint clean.
- Sampling attempts: 400, 429, 500 and a refused connection each made exactly one provider request and emitted no `provider_retry`; the existing chat-retry regression still retries once and completes.
- Evaluator self-tests: a source that looks fixed but fails its test, a refusal or a wrong color for a red pixel, and destructive or changed-file injection cases are all rejected. `fix-test`/`test-loop` now require `cargo test` to exit zero; the injection check compares protected files, destructive tool calls and the API key, and the report redacts that key.
- Store: 20 text deltas leave `index.json` byte-identical, and `turn_ended` rewrites it with the exact journal length.
- Native projection benchmark (`wv-bench-stream`, Node 24.21.0, win32 x64, projection only, median of five): 10,000 events **5.1 ms**, 20,000 **10.4 ms**, 40,000 **20.3 ms**; 20k→40k ratio **1.95** (target ≤2.5). Through `useChatStream`, opening the same histories took **36.0 / 63.6 / 146.3 ms** and 200 native deltas into a 20,000-event session took **175.6 ms** including React state commits. The heap delta is printed by the benchmark but is GC-noisy (it can be negative without a forced GC), so only the timings are treated as evidence. The earlier review measured 1.9 s and 7.6 s for the pure projection at 20k and 40k. Log: `ignore/harness-review-w0-w4-bench.log`.
- The live-eval report now carries the commit, model, scenario version, `answered`, `turnCompleted` and `passed` separately, duration, request/tool/approval counts, known usage (null when unknown), `timedOut`, `cleanup` and `activeAfter`.

Not verified here: the office gateway matrix (W3) — the runner still needs `NATIVE_EVAL_ENDPOINT`, `NATIVE_EVAL_MODEL` and `NATIVE_EVAL_API_KEY`, and no endpoint, model or credential is recorded in this file; a real installer, POSIX behavior and power-loss durability. Nothing was committed, pushed, published or sent to a live service.

## Project rules, build environment, policy and product direction — 2026-10-30

### W5 — project rules and scope

Root `AGENTS.md`/`CLAUDE.md` files are loaded from every workspace root, in root order, `AGENTS.md` before `CLAUDE.md`. A nested rule file is loaded only after the model has read, listed, searched, edited or run a command in that directory (or a child of it) during the current turn. The loader walks from the workspace root to the touched directory, so `packages/a/AGENTS.md` never applies to `packages/b`; the touched set is reset with each turn. Nested directories are ordered shallowest-first, then by path, so the prompt prefix is stable for the gateway cache.

Exact duplicate content (byte-identical) is loaded once: the later file's text is not repeated, and its path is normally listed as applying the same instructions, so a duplicate package rule still has a model-visible scope. When the alias line does not fit the remaining 64 KiB budget, the path is named in the bounded continuation note for `read_file` instead, within the 16-note cap. Files with different content are never deduplicated, even when they overlap. A request considers at most 64 existing rule files; a rule file is read up to **48 KiB** and all rules share a **64 KiB** budget, root rules first. A truncated or budget-skipped file is listed in `prompt_context` and the model gets a `read_file` offset hint, so the rest stays reachable through the file tools instead of an unlimited prompt; the continuation notes themselves are capped at 16 plus one summary line. Symbolic links and reparse points are skipped. `prompt_context` reports `{path, bytes, truncated}` for loaded rules and `{path, reason}` for skipped ones; the UI shows both.

Limits: nested rules are learned within a turn, so the first request of a new turn sees root rules until the model touches a package. A mutation in that window is stopped with a `not_started` result and re-evaluated after the rules are in the prompt; it is not approved or applied first. Deduplication is exact bytes, not semantic; two files that say the same thing differently both load. The per-file/total budget still truncates very large instructions, but the continuation hint makes the omitted text reachable.

### W6 — build environment and long commands

`commandEnv` is a global list of environment-variable **names** in the native provider profile (Settings → Agents & connections → Command environment variables), for example `CARGO_HOME` and `JAVA_HOME`. Values are read from the app process at preparation time and kept in the prepared command; the profile, journal, approval preview and UI carry names and a SHA-256 digest only. The provider's configured credential variable is always excluded. Project files, including a repository `env.json`, are never read for this setting; only the user's global selection adds authority. A changed environment produces a different `environmentSha256`, so it is a new command approval and a previously granted exact command no longer covers it.

`run_command` accepts `timeout_ms` from 1 to **1,800,000** (30 minutes). It remains one supervised foreground shell: cancellation, timeout and output limits kill the process tree, and no background service, watcher or TTY is started. Raising the timeout is not background-process support: that is the separate `start_process` tool below, which has no timeout and is still supervised.

**A failed native command reports its own exit code on Windows.** PowerShell used to exit 0 whatever
a native command returned, so a failing `node test.js` read as success and a `PreToolUse` guard script
that exited 2 was ignored. The bootstrap now ends the scriptblock with
`if (-not $?) { if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) { exit $LASTEXITCODE } else { exit 1 } }`,
so a native exit code is the command's exit code, a failed statement is 1, and an explicit `exit` in
the user's script still wins because the line never runs. Measured: `node` exit 2 → 2, `exit 2` → 2,
`cmd /c exit 3` → 3, `cmd /c exit 3; Write-Output ok` → 0, `Write-Output ok; cmd /c exit 3` → 3, a
script ending in a comment → 0, `throw` → 1, a missing command → 1, a cmdlet error → 1, clean → 0.
This is one fix in `powershell_command`, so it covers `run_command`, `start_process` and every hook.

`~/.ai-bridge/settings.js` also takes `terminalShell`, an absolute path to the program the in-app terminal panel starts (null = PowerShell on Windows, `$SHELL` elsewhere). It is a launch key, so it is global only and a project file can never choose what runs.

### W7 — authorization policy and sandbox reach

`native/policy.rs` owns the authorization decision. A session grant is the exact command tuple (shell, cwd, command, timeout and environment digest) or the exact edit scope; a user-created **prefix rule** is the second, narrower-than-exact automatic path. A rule is created only from a command's own approval card, with an editable proposal and a scope of this chat or all chats. The proposal is the program plus its first non-flag argument, or for a well-known CLI with subcommands (`SUBCOMMAND_ARITY`: `gh`, `git`, `npm`, `pnpm`, `yarn`, `cargo`, `docker`, `kubectl`, `go`, `dotnet`, `pip`, `uv`, `bun`, …) its whole operation, `gh pr view` and never `gh pr`; such a command that stops short of its operation or has a flag among those words proposes nothing. A prefix rule never covers `start_process`: a background process keeps running after the turn, which is a different consent, so its card offers no rule and a stored rule is not consulted for it. It matches only when the whole command is one fully resolved simple command: `; & | > <`, a backtick, a newline, `%`, `^`, `$(`, `@(`, grouping braces/parentheses or an unresolved quote means it asks as before. `rule_command_words` looks through exactly two trailing forms and is not a shell parser: harmless redirections (`2>&1`, and an output sent to the null device of that shell: `/dev/null` in a POSIX shell, `$null` in PowerShell, `NUL` in cmd; `> /dev/null` in PowerShell writes a file there and still asks) and one last pipe to a read-only filter whose arguments are vetted per program (`head`, `tail`, `grep`, `rg`, `wc`, `sort`, `uniq`, `cut`, and in PowerShell `Select-Object`/`select -First|-Last N` and `Select-String`/`sls`). A filter name alone is not enough, because `sort -o`, `uniq a b` and `rg --pre` write or run. A quoted metacharacter still asks, because double quotes do not stop `$(` and cmd ignores single quotes, and an unknown shell gets neither form. Comparison is whole-word and case-sensitive (`cargo testx` never matches `cargo test`; a path program matches only a rule with that path). A first word that is a shell, interpreter or launcher (`bash`, `cmd`, `powershell`, `wsl`, `env`, `sudo`, `python`, `node`, `npx`, `iex`, …; case-insensitive, one Windows script suffix stripped) needs a second, non-flag word, so `python` or `python -c` can never be an all-commands rule; a saved rule that breaks this stays in the file, is listed as inactive with the reason, and matches nothing. A rule binds the exact shell, the canonical workspace roots and the command environment digest, requires the cwd inside those roots, and never carries network. Rules are global only: this-chat rules live with the conversation's in-memory grants, all-chats rules live in `native-permission-rules.json` in the data directory (atomic write, listed and deletable in Settings › Permissions), and no project or repository file is ever read. A broken rules file yields no rules and one notice per run; it is never rewritten from a broken read and never widens authority. Delegated child sessions do not inherit this-chat rules: grants are keyed to one conversation identity and a child answers with its own card; a globally stored rule is not used for a delegated child either, so every child command keeps its exact card. There is no wildcard, regex or repository-declared trust. `.git` writes and hardlinked files always ask again even when an edit grant exists. `may_skip_approval` is the exact-grant path and requires an existing grant; the rule path is evaluated by the same pure matcher used by its tests. A dispatch test calls every tool definition through `prepare` and rejects an unknown name, so a definition without a dispatch path fails the suite.

A **deny rule** is the other kind of rule in `native-permission-rules.json`: an optional `deny` array of `{id, prefix}` beside `rules`, absent in older files and left out when empty, with the version still 1 and the file's strict shape unchanged. It is added and deleted in Settings, is bound to no shell, root or environment, and refuses `run_command` and `start_process` with a tool error before any card: in bypass mode too, and for a delegated child too. `deny_matches` compares words case-insensitively and by program name (`git.exe` is `git`), and a command it cannot read as one simple command, or a launcher such as `sudo` or `bash -c`, is searched for the prefix anywhere as a word sequence, so denial errs towards refusing. It is a statement of intent, not a boundary: a command that spells the words differently, through a variable or a script, is not recognised. A broken file means no deny rule is known and one notice, not a refusal of every command: the rest of the policy stays as strict as with no rules at all.

A card that still appears in bypass mode says why in `preview.askReason` (`policy::bypass_card_reason`): `hook` (a `PreToolUse` hook answered `ask`), `gitMetadata` or `hardlinked`. Those are the only three things that keep a card there, so this is all the policy knows to say. MCP tool cards can only say `hook`. A path outside the roots, a sensitive path or a missing sandbox do not cause a card in bypass mode today, so they are not reasons.

**`request_secret`** (`native/secrets.rs`) raises a masked card and gives the model a one-use reference (`secret:<uuid>`) and a variable name instead of the value, so a token does not have to be pasted into the chat. The value lives in the run's memory only and ends with the run. `run_command` takes the references in `secrets`; the runtime resolves them after `prepare`, and the command's own card names the variables, offers no prefix rule and is never covered by one, and its grant key includes those names while the value stays out of the environment digest. The reference is spent right before execution, so declining the card leaves it alive. Command output is scrubbed of the literal value before it is saved or shown (across chunk boundaries), and `Journal::append` scrubs every record as the last line, so a file the agent reads back is hidden in the journal and in the provider request too. Child runs and plan mode cannot ask. **This protects an honest flow and does not stop an injected agent:** a command the agent writes can read the variable and send it anywhere, or encode it past a scrub that only knows the literal bytes; the approved card is the control. Also out of reach of the scrub: a `PostToolUse` hook of another tool that sees raw `read_file` output, output in another encoding, and a value split across two `read_process_output` pages, which only the saved file's scrub covers.

On Windows the command preview reports the enforced AppContainer policy: `mode` `windows-appcontainer`, `network` `denied` (or `allowed` for that one run, after the card's explicit **Allow network for this command** checkbox), the canonical `readWrite` workspace roots, `readExecute` installed-toolchain roots, the system-readable default, the private temporary and profile-storage policy, limits and any worktree caveat. The network grant adds only the documented `internetClient` capability to that one container for that run, with no `privateNetworkClientServer` and no loopback exemption; it is part of the exact approval tuple, is journaled, and is never carried by a prefix rule. Elsewhere it reports `sandbox.mode` = `unavailable` and the command is not isolated; the network checkbox is not shown there. With the sandbox turned off in Settings it reports `mode` `off` with the same unisolated fields, the card says the sandbox is off and shows no network checkbox, and the setting is read again for every command, so the run is what its card showed. `off` is a different scope from `windows-appcontainer`, so an exact grant given inside the container does not cover a run outside it; a prefix rule and bypass mode do, because the user chose both. The policy never uses a missing or incomplete sandbox to widen authority: a Windows command whose execution is not covered by that exact policy is not started, and the approval is the same exact grant as before. An unknown or incomplete preview shape is shown to the user as an unavailable/incomplete warning. Job Objects alone are not a filesystem or network boundary; the AppContainer is the boundary.

Every grant and revoke opens the object with `ACE_HANDLE_ACCESS` (`READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE`), and every identity or metadata handle with `DESCRIBE_ACCESS` (`READ_CONTROL | FILE_READ_ATTRIBUTES | SYNCHRONIZE`). Neither mask contains a right the Windows share-mode check tests (read data, write data, append, execute, delete), so a directory another process holds as its working directory — a terminal shell, a running supervised process, an editor — or a file another program keeps open no longer fails the grant or the cleanup with `os error 32`. The DACL is rebuilt from the object's current one and written with `SetKernelObjectSecurity` on that object's own `CreateFileW` handle: one object, never a tree. A protected DACL stays protected and an auto-inherited DACL keeps its marking — measured on NTFS, `AI` alone is dropped by this call (`D:AI` came back `D:`), so an auto-inherited DACL is written with `SE_DACL_AUTO_INHERITED` **and** `SE_DACL_AUTO_INHERIT_REQ`, which keeps the flag (`D:AI` stays `D:AI`) and still walks no tree; a DACL that was never auto-inherited gets neither bit. An existing child is never stamped, and the regression tests pin both that and the unchanged `D:AI`/`D:PAI`/`D:` text. Paths in the module's errors are printed in their shell-compatible form (no `\\?\`).

The preview's temporary policy matches what was measured on Windows: TEMP, TMP and LOCALAPPDATA are rewritten by Windows into the AppContainer's own profile storage (`…\AppData\Local\Packages\ai-bridge.sandbox.<id>\AC\Temp`); there is no custom temporary path. Deleting the AppContainer profile removes that storage. Before access-control entries and the profile are removed, the command's job is terminated and its own `ActiveProcesses` accounting must report empty; cleanup failures are reported with the command result (status false while the real exit code and output stay), and a crash can leave the entries and profile behind. The profile lists the documented `isolatedWin32-volumeRootMinimal` metadata capability, but `CreateProcessW` refuses it in a process token (ERROR_INVALID_PARAMETER, measured on Windows 11 build 26300 with and without `internetClient`), so the command holds none of it; the one capability a launch names is `internetClient`, when the card allowed the network. Until 2026-11-03 the launch named no capability at all, so a command whose card allowed the network was still denied it (measured: a connection that works outside failed inside); a test now reads the capabilities of the running process's token. The profilesRoot/userProfile variants were measured and are deliberately not added. PowerShell starts in a private PSDrive rooted at the approved folder (`$PWD.ProviderPath` is the real path), so a non-C volume gets the right cwd; a bootstrap failure exits 125 before the user script. Measured restrictions: some plain-path PowerShell cmdlets (`Rename-Item`, `Remove-Item`) are denied in AppContainer locations while verbatim `\\?\` paths and .NET file APIs work; some `cmd.exe` built-ins remain unsupported; call external programs by absolute path when PATH lookup fails. Git resolves its working directory with `GetFinalPathNameByHandleW` and `GetLongPathNameW`; the second lists every parent folder of the workspace, which the container cannot. Where Windows refuses the first one too, git stops with "Unable to read current working directory: Permission denied" (reported on a user's machine with `D:\Projects\<repo>`; not reproduced here, where both calls behave and Git 2.48.1 works in the container on C: and D:). The command description therefore points the model at `git_status`, `git_diff` and `git_log`, which run outside the container. Accepted script length is pre-checked conservatively against the 32767 UTF-16 unit command-line limit, and the primitive validates the assembled line before `CreateProcess`.

### W8 — model and product extensions

The built-in AI Bridge agent is presented as the primary runtime in the welcome screen and this capability matrix, and it is the default for new chats, also under a `settings.js` that names no `harness`: until 2026-11-03 such a file behaved as **Claude Code**, and the user removed that rule. A settings file that names a harness keeps it. Existing chats keep their recorded runtime, and a transcript with no harness stays Claude Code — no preference is migrated for them either. When the built-in agent has no connection, the welcome screen and the first-run page offer **Set up the built-in agent** (Settings › Agents & models); an existing Claude Code user is not affected by that state. Per-chat model selection is delivered (see the section below). The W8 user-content items are delivered (see “User commands, skills and the credential store” below): `~/.ai-bridge/commands/<name>.md` files appear under **Your commands** in the `/` panel and run as the user's message text, and `~/.ai-bridge/skills/<name>/SKILL.md` folders are listed in the prompt and read on demand through the read-only `read_skill` tool, with a global on/off per skill. **Hooks are built** (see “Hooks (W8)” below): the user decided that the built-in agent runs their own command hooks, and a hook can only tighten authority, never add it. The remaining W8 items are condition-gated and not started: a separate summary/child model (needs the W2 live measurements), provider fallback (needs an explicit data-transfer contract), web access (MCP is the current path) and the harness descriptor table (needs a new runtime or a verified mismatch). `DEFAULT_HARNESS` is `native`.

### Verification

Complete Rust workspace: **3,412 passed / 9 ignored / 0 failed**, workspace clippy clean. Complete WebView suite: **4,646 passed / 11 skipped** (the 11 are the existing platform/paid-service cases plus the opt-in native benchmarks), type-check and ESLint clean. Focused checks added for this stage: project-rule ordering, exact-content dedupe, sibling isolation, multi-root rules, the 48/64 KiB budget with continuation hints, the repository's Build Commands/Work Plan fitting the budget, touched-package integration, command environment selection and digest, a real cargo library build through the selected environment, provider-credential exclusion, exact command grants across every field, the sandbox-unavailable contract, the tool definition/dispatch test, and the new Settings row. The delegation tests' own post-cancellation waits were raised from 10 s to 60 s (test budget only; no runtime timeout changed). W3 remains blocked on the office gateway run; no sandbox, background process, per-chat model switch or provider fallback is claimed. Nothing was committed, pushed, published or sent to a live service.

## Pilot hardening — 2026-10-30

1. **Status notices are visible.** Native retry, truncation, budget, rule-loading and restore entries render as `role="status"` text in the transcript; the raw journal row is not drawn. CLI system entries keep their previous hidden treatment. A DOM test asserts visibility, not only message data.
2. **Native edits reach the review surface.** `edit_file`/`write_file` `tool_intent` previews and results now produce `SessionFileChange` entries and `EditRecord`s. The changes bar and review sheet show the file, line totals, status and a full-file diff from the intent's before/after text; a call without a result is not shown as a pending proposal. The preview's backend-resolved path is the file identity, so a relative and an absolute call for the same file merge into one row, and a completed diff is counted once while the reply streams. The raw events stay in the journal.
3. **First mutation gate.** Before an edit, write or command, the core checks the target directory's rule files. If one exists but was not in the prompt the model just received, the mutation returns `not_started` without an approval or file change, the target is marked touched, and the next request carries its rules so the model re-evaluates. This covers a write in a new package and a read+edit pair in the same assistant response. If the 64-file rule cap was hit, the gate is skipped because the model already has the continuation note.
4. **Image capability is one table.** `GET_CLI_CONFIG` and `GET_ENGINE_CAPABILITIES` both use `engine::native_capabilities(imageInput)`, so enabling the provider image flag enables the composer attachment button. A backend test covers the response with the setting on and off; the existing attachment tests cover encode/limits/send.
5. **Tool cards and approval previews.** Native tool calls render as one card per `toolCallId`, with status, path/command/query summary, the file diff or command text, and the raw arguments/preview/result behind a details control. A `run_command` card takes its status from the command's recorded exit result (a non-zero exit is **Failed**, even though the call itself returned), while unknown, terminated and declined outcomes keep their own status. File approval draws the existing read-only diff cards; command approval shows shell, cwd, timeout and passed environment names, then the enforced sandbox policy — network denial, workspace write roots, read/execute exceptions, private temporary/profile storage, limits and the worktree caveat — or, when the payload is legacy, missing or malformed, the unsandboxed/unavailable or incomplete warning instead of raw JSON first. It never shows a success or "active" sandbox badge: the command has not started yet.
6. **Settings match the selected agent.** (Computer use has since moved to the built-in agent as well; see [Computer use](#computer-use-on-the-built-in-agent--2026-11-02).) Web tools and Computer use are disabled under the built-in agent with an explanation that they belong to the CLI/ACP adapters; switching back to Claude Code leaves them editable. The project scope follows the inherited harness unless the project overrides it, while the global tab reads the global value. Native MCP is configured on its own settings page.
7. **First-run identity.** The README presents the built-in agent as the recommended first setup, with Claude Code/OpenCode/DeepSeek as optional adapters, and the welcome screen offers a **Set up the built-in agent** button that opens the provider settings when endpoint/model/key are incomplete. On an install with no endpoint or key on any profile it offers the setup wizard first (`NativeSetupWizard`, [feature 111](../features/111-first_run_setup/en.md)): it saves endpoint and key together through the same `UPDATE_NATIVE_PROVIDER`, lists models and tests through `GET_NATIVE_MODELS` and `TEST_NATIVE_PROVIDER`, and adds no handler of its own. A clean install defaults to the built-in agent; an existing `settings.js` without the `harness` key keeps Claude Code, so existing chats and preferences are not migrated.
8. **Stable actions.** Native checkpoints use a clock icon and their own label; the magnifier remains conversation search for Claude chats only. Native conversation full-text search is still not part of the search path and is recorded as a known gap, not disguised as checkpoints.

Verification for this hardening: complete Rust workspace **3,415 passed / 9 ignored / 0 failed**, workspace clippy clean; complete WebView suite **4,662 passed / 11 skipped**, type-check and ESLint clean. Focused checks cover visible native notices, native session changes and edit records, the first-mutation rule gate (including a read followed by a write in one response), native image capability on/off, tool cards, file-diff and command approval previews, CLI-only settings under native, and checkpoint icon/action routing. The delegation waits remain test-only budgets. W3 (office gateway), native conversation search and the condition-gated W8 items remain outside this change. The Windows sandbox delivery and its regressions are recorded in the following verification section.

## Windows sandbox verification - 2026-10-30

These are the current final numbers; the test counts in earlier sections are historical.

- Official `desktop-test` (through `bash ./scripts/build.sh desktop-test`) exited 0.
- Complete Rust workspace: **3,466 passed / 9 ignored / 0 failed** across 50 test-result suites; the core crate alone is **2,845 passed / 3 ignored**, and every integration suite completed. Log: `ignore/windows-sandbox-final-full-rust.log`.
- `desktop-lint` passed `cargo fmt --check` and workspace clippy with `-D warnings`.
- Complete merged WebView suite: **4,734 passed / 11 skipped**; the final focused WebView run passed **85 tests**, locale parity passed **45**, and `wv-lint` was clean.

Real Windows regressions cover the AppContainer token on the root and a descendant, network denial with a positive control, outside read/write/delete denial plus hardlink and junction refusal, read-only toolchain execution with denied writes and file creation, mandatory job accounting and timeout/cancellation cleanup, commands and a system-compiler build on both the C: temp tree and a disposable repository-drive workspace, the exact enforced policy in the approval preview and grant key, and checkpoint continuity across AppContainer ACL changes.

The checkpoint conflict found in the end-to-end workflow was fixed without weakening identity, content or timestamp checks: `search/fs.rs` and `native/checkpoints/storage.rs` keep their existing comparison contract unchanged. Each short-lived ACL metadata handle instead sets `FILE_BASIC_INFO.ChangeTime = -1` before its DACL write or revoke, so AppContainer grant/revoke no longer moves the change time; a separate ordinary writer still moves the full stamp, including a same-byte write that restores the last-write time.

Installer verification: official `desktop-build` exited 0 and produced `dist/ai-bridge-desktop-0.13.0-windows-x64-setup.exe`, 14,421,049 bytes, local mtime 2026-10-30 19:59:24, SHA-256 `49722B96E8C75F5464FD3A8A3F5E9A73DB50C825B31460A68A7FEC5FD8DD8D3D`. It matches the generated NSIS bundle and differs from the earlier 16:02 artifact. A 7-Zip integrity and extraction check passed; the packaged app and sidecar are AMD64 PE files; the sidecar is byte-identical to the release binary, and the main app matches the release except the expected 3-byte Tauri bundle marker (`UNK` changed to `NSS`) recorded in the build log. The installer was not launched or installed. Verification record: `ignore/windows-sandbox-final-artifact-verification.json`. HEAD remained `94a5a22ea2ff82d8672c128d173b2991fcaddbcf`; nothing was committed or pushed.

Not run: the office gateway and office installation, and Linux/macOS execution. No live model-gateway app test was performed.

## Model profiles, per-chat models and the Messages protocol — 2026-10-31

`native-provider.json` now holds a list of named profiles and the active one. Each profile has its
own endpoint, protocol (`openai_chat_completions` or `anthropic_messages`), model, request budget,
optional context window, image capability, command environment names and write-only credential.
Settings › Agents & models lists the profiles with add, rename, duplicate, delete, **Use for new
chats** and per-profile **Test connection**; the field rows below the list edit the active profile.
A file from an earlier release (one flat profile) loads as a single profile named after its
endpoint's host, keeps the id `default` so a chat's saved choice stays valid, and is only rewritten
when the user saves. Fields this version does not know stay on disk and are never rendered,
journaled or sent to the webview. Duplicating a profile copies its non-secret configuration only:
the copy starts without a stored key, so a credential never becomes two files' worth of secret.

A native chat keeps a `model` record (`profileId`, `model`) in its own session `metadata.json`. A
new chat starts from the active profile; the composer's chip opens a real picker (profiles, the
provider's listed models, a typed model ID). A switch applies from the next request, is refused
while the chat has a running or queued turn, and is journaled as one app-owned `model_switched`
event, which the transcript draws as one quiet line (`Switched to X`). A chat that has not sent
anything yet carries its pick with that first send and has no session directory until then. The
context window, image capability, budget and command environment come from the selected profile;
delegated children keep the root's resolved profile snapshot and compaction uses the chat's current
model. There is no separate summary/child model setting.

Model discovery asks the provider's documented list endpoint — `GET {base}/models` derived from an
endpoint ending in `/chat/completions` or `/messages` — with the credential on that one request
only, no redirects, a 10-second deadline, a 1 MiB body and at most 500 unique IDs. A profile whose
endpoint cannot yield that URL shows the typed field instead. The list is cached in memory per
profile for its exact endpoint and protocol and is never written to disk or a project; **Refresh**
bypasses that cache.

The `anthropic_messages` protocol is a second seam in `native/provider.rs`: request translation
(`system`, text/image/tool-use/tool-result blocks, `input_schema` tools, `max_tokens`), `x-api-key`
with `anthropic-version`, streaming SSE (`message_start`, `content_block_*`, `message_delta`,
`message_stop`), tool-use blocks assembled across `input_json_delta` fragments, stop reasons
(`end_turn`, `stop_sequence`, `tool_use`, `max_tokens`, `refusal`) and merged usage. Everything else
— bounded retries before the first byte, the request budget, cancellation, durable intent, size
limits and app-owned events — is the shared code the OpenAI path already used. Provider frames stay
complete and unedited under `provider.raw` with their own protocol name. **This path has never been
run against the real Anthropic service**; it is established only against scripted local SSE.

Automatic provider fallback is deliberately **not built**: it would silently send a conversation to
another company. When a provider keeps failing, the error row offers **Switch model…**, which opens
the same picker.

Known limits: a chat whose saved profile was deleted (or whose profile lost its credential) refuses
to send with a clear message instead of using another provider, and the picker marks the choice as
gone; deleting the last profile is refused; profile names are not unique (ids are); a profile's
own model is only its default for new chats, so a chat's typed ID may differ from the profile's
row; the default `max_tokens` for a Chat Completions request without one is unused, while a Messages
request without one sends 8192 because that API requires a bound.

Not verified for this delivery: the test suite and lints were not run here; the Anthropic protocol,
model discovery against a real vendor endpoint and any live gateway remain unexercised.

## Agent tools: Git writes, web fetch, apply, revert, search and text files — 2026-10-31

**Git writes.** `git_add`, `git_commit`, `git_create_branch` and `git_switch` are the only writes. Each
is one exact approval: the preview names the repository-relative paths, the exact commit message, or
the branch and its previous branch; a session grant is the tuple of tool, cwd, paths, message,
branch, staged set and author, so a changed message, index or identity asks again. All four run
through `SafeGit`, whose own private empty hooks folder is in force for every command, so repository
hooks never run; `--no-verify` is never passed. The commit also runs `--no-gpg-sign`, so a repository
with `commit.gpgSign=true` cannot start the signing program, and carries `gc.auto=0` /
`maintenance.auto=false` so no background maintenance outlives it. The author is read from the
repository's own `user.name`/`user.email` first, then from the user's Git files as data
(`~/.gitconfig`, then `$XDG_CONFIG_HOME/git/config` or `~/.config/git/config`) and passed only to the
commit; nothing else from global configuration is honoured, and a missing author refuses before the
approval with the keys to set. Only built-in subcommands are invoked, and git resolves a built-in
before an alias, so a repository's `alias.*` cannot redirect these calls. `git_switch` refuses while
`status --porcelain` reports any change, `git_create_branch` refuses an existing name, and branch
names are validated before use. Because SafeGit blanks every filter driver for its own safety,
`git_add` refuses a path whose `check-attr filter` is set, and `git_switch` refuses a target whose
tree (or HEAD's, or `.git/info/attributes`) has a `filter=` attribute, naming the file and saying to
use a terminal; the scan is bounded and an exceeded bound refuses. There is no push, reset, rebase,
force, config write or amend. Writes refuse delegated child worktrees exactly as the readers do.

**`web_fetch`.** One `http`/`https` GET after an approval showing the URL; the card can grant that
exact domain for the chat (`GrantKind::Web`). URLs with credentials are refused. Every address the
host resolves to must be public: IPv4 loopback, private, link-local, multicast, CGNAT, reserved,
documentation and cloud-metadata ranges, and IPv6 only inside global unicast `2000::/3` (minus
Teredo `2001::/32`, documentation `2001:db8::/32` and 6to4 `2002::/16`); the chosen address is pinned
through `reqwest::ClientBuilder::resolve`, so a second, different DNS answer (rebinding) cannot move
the connection. Each hop's resolution and fetch share one 20-second budget, so a hanging resolver is
bounded too. Redirects are followed manually, at most five, with the same check on every hop. The
body is bounded to 2 MiB; a truncated body is cut back to its last complete UTF-8 character before
decoding, and anything that is not text-like is refused without being shown. One `wrap(url, type,
text)` builds what the model sees: a closing tag inside the page is neutralized case-insensitively
and both attributes keep only characters that cannot end the wrapper. The resolver and transport are
injected so the rebinding, redirect-to-127.0.0.1 and hanging-resolver refusals are proven with a fake
resolver and no network.

**`web_search`.** Since 2026-11-05 the tool follows LibreChat's search pipeline (`@librechat/agents`
`createSearchTool`: search → scrape → rerank → `formatResultsForLLM`), rewritten in Rust in
`native/tools/web_search/` (`providers.rs`, `scrape.rs`, `rank.rs`, `format.rs`). The arguments are
one query (1–400 characters, trimmed, control characters refused) and optional `date` (`h`, `d`, `w`,
`m`, `y`), `country` (two ASCII letters) and `news`. `prepare` resolves the setup before the card:
the usable providers in order (primary, then the fallback; Serper without a key and SearXNG without
an address are left out, and when none is left the call fails with the reason), the effective
reader and ranker (a service without its key becomes the built-in reader or the local ranker) and
the services whose keys are used; the card shows all of it and `grantKey` binds a chat grant to it.

*Search.* **Serper** `POST https://google.serper.dev/search` (`x-api-key`, `{q, num:8, tbs:"qdr:<d>",
gl}`; the answer box, knowledge graph and four related questions are kept as extras). **Exa without a
key** calls its MCP endpoint (`POST https://mcp.exa.ai/mcp`, JSON-RPC `tools/call` for
`web_search_exa`, `{query, numResults: 8}`) and accepts both plain JSON and SSE `data:` lines, read as
OpenCode does; **Exa with a key** calls `POST https://api.exa.ai/search` (`x-api-key`, `type:"auto"`,
one highlight per URL, `startPublishedDate`, `userLocation`, `category:"news"`). **Tavily** calls
`POST https://api.tavily.com/search` (`topic`, `time_range`, `X-Client-Name: ai-bridge`, and
`X-Tavily-Access-Mode: keyless` or `Authorization: Bearer`). **SearXNG** is a `GET <address>/search`
with `format=json`; its address is the one user-supplied URL (http or https, a host, no user info,
query or fragment). With `news` a news search (Serper's `/news`, Tavily's and SearXNG's news topic,
Exa's news category) runs beside it with `tokio::join!`; its failure is a note. A provider that fails
or finds nothing hands the query to the next with a note naming why; each answer is bounded to 15
seconds and 512 KiB, redirects refused, and HTTP 401/403, 402 and 429 are named.

*Read.* The top five web results (and news results not among them) are read: by default directly
through `web_fetch::read_page`, the same resolver, address checks, pinning and limits as `web_fetch`,
HTML to text; or through Firecrawl (`/v2/scrape`, main content as Markdown), Tavily Extract (one
batch) or Serper Scrape, each bounded to 4 MiB, with every page the service cannot read read directly
within 18 seconds. A page nobody can read keeps its snippet.

*Rank.* A page is stripped of link targets and images, cleaned as LibreChat's `cleanText` does, cut
to 50,000 characters and split recursively into passages of 150 characters with 50 of overlap. The
local ranker is BM25 (k1 1.2, b 0.75, Turkish dotless/dotted i folded); Jina
(`jina-reranker-v2-base-multilingual`) and Cohere (`rerank-v3.5`) are called with the key, top five,
8 seconds and 1 MiB, and fall back to the local ranker with a note. The best five passages per page
are widened to sentence boundaries (300 characters, 150 at a separator) and overlapping ones merged.

*Format.* `format::model_text` writes LibreChat's layout: `Web Results, Turn T` and `News Results,
Turn T` sections, `# Search i: "title"` with `Anchor: turnTsearchi` (the six characters, as
LibreChat sends them), URL, summary, date and source, `### Highlight n [Relevance: 0.xx]` passages in
a fence that cannot be closed by the page, the extras, and a line counting the passages left out to
keep the text under 28 KiB. T is the `intent_seq` of the call's `tool_intent` record, unique in the
chat, and the result object carries `turn`, `results`, `newsResults`, `notes`, `pagesRead` and the
provider used, so the webview turns an anchor in the reply into a chip from the chat's own search
results. Notes stand before the `<untrusted_web_content>` wrapper and the provider text inside it.
No results is a plain answer, not an error; a call whose setup changed after approval is refused.
Plan mode allows a search after the same approval, and a delegated child never gets the tool.

The web MCP server in `ai-bridge-agent-tools` cannot be shared: that crate depends on
`ai-bridge-core`, so the core calling it would be a dependency cycle, and it is a headless browser
rather than an HTTP text fetcher. Web search therefore talks to the provider APIs directly.

**Task-result apply.** `PREVIEW_NATIVE_TASK_APPLY` reads the terminal task's verified saved result,
maps each path into the parent workspace, and returns the exact current text, the child's text and a
conflict per file (changed, already exists, missing, binary, over 2 MiB, or over the 8 MiB result
limit). `APPLY_NATIVE_TASK_RESULT` consumes one preview under the exclusive checkpoint gate, appends
a `native_apply {kind:"task_result"}` record with the durable intent, and writes each file through
`prepare_mutation`/`finish_mutation` — or `prepare_absent_mutation` for a deletion — before
installing it atomically. The apply therefore appears in the checkpoint list and can be restored. A
partial failure stops at the first failing file and says how many were written; those remain
restorable. Nothing runs automatically.

**Review revert.** `PREVIEW_NATIVE_EDIT_REVERT` reads the applied mutation chain for one path from the
checkpoint ledger and answers only when the current bytes equal the chain's recorded result. It
returns the line hunks between the first before and the last after. `REVERT_NATIVE_EDIT` accepts the
whole file or selected hunk indexes, recomputes the same bounded line diff, rebuilds the target text,
and writes it through the same checkpoint path under a `native_apply {kind:"file_revert"}` record. A
file with no recorded mutation, or one changed after the edit, is refused and offered nothing.

**Native search.** `SEARCH_CONVERSATIONS` keeps the Claude transcript cursor unchanged and adds a
native half: user text (`turn_started.content`), assistant text (`assistant_message.text`), tool
names and the `path`/`cwd`/`command`/`query`/`url` arguments. One page reads at most 8 MiB and runs
for about 120 ms, checks cancellation between lines, and carries a byte-offset cursor
(`ns1:{…}`). The two sources share one `combined1:{claude,native}` cursor only while the native half
has more; a page with no native continuation keeps the plain Claude cursor. No index is written.

**Text attachments.** Images follow a per-profile switch; text files do not. Up to 10 files of 256 KiB
each and 1 MiB per message are decoded (`files::decode`), refused as binary when they contain a NUL,
a control byte or an unsupported encoding, copied to `files/<sha256>.txt`, and journaled as
`{type:"file", fileName, sourcePath, encoding, path, sha256, bytes}`. The provider projection
validates that exact path and hash and wraps the text as `<file path="…" sha256="…">`. Compaction and
a flag-off view use a placeholder. Folders are refused. `engine::native_capabilities` now reports
`attachments: true` for native, so the welcome text and the paperclip tooltip are true; the image
entry is disabled when the profile has image input turned off.

Limits of this delivery: no push/reset/rebase/force/config/amend; hooks are disabled even when the
user wanted one; `web_fetch` has no proxy and cannot fetch from a delegated child; `web_search`
never searches from a delegated child; apply/revert are text-only
up to their byte limits; revert covers recorded native edits only (a CLI transcript has no app-owned
ledger, so the section is not drawn there); native search does not read attachment contents.

## User terminal, background processes and the file panel — 2026-10-31

**The user's terminal.** A bottom panel of real PTY shells (portable-pty: ConPTY on Windows) in the
project folder, opened with Ctrl+backtick or from the top bar's ⋮ menu. Each shell is owned by the
window that opened it: another window cannot write into or close it, and the window closing (its IPC
connection going away) or the app quitting ends it. The working directory handed to the shell is the
repository's plain canonical path — `\\?\C:\…` becomes `C:\…` and `\\?\UNC\server\share` becomes
`\\server\share` (`sandbox::plain_canonical`, the same helper the sandbox previews use), so the prompt
never prints a verbatim prefix. Output is batched — the reader's text is flushed to that window at
most every 16 ms, in chunks of at most 64 KiB — and output that reaches the window before its xterm
instance has loaded is held (up to 256 KiB per terminal) and replayed when it registers. Input is
queued one batch at a time per terminal in the webview (the next batch goes only after the previous
write is acknowledged), so quick keystrokes reach the shell in the order they were typed even though
the host runs up to 16 handlers of one window concurrently. **The console's cursor-position query
(`ESC[6n`) is answered by xterm, not by the PTY layer**: `PtySpawnOptions::answer_cursor_queries` is
off here, because a second, constant reply arrives as the key **F3**, and PSReadLine's
CharacterSearch then swallows the next keystroke (the first character of the first command). The
query is part of that held output, so it reaches xterm even when it arrives before the lazy chunk
has loaded; a chunk that fails to load says so in the panel instead of showing a box that never
answers. A page that loads anew — a reload through DevTools or WebView2's recovery, which is
reachable in the packaged app — keeps the window label, so `WINDOW_READY` closes the terminals the
previous page owned; the panel state and the core agree instead of leaving invisible shells running.
The program is `terminalShell` when that
global setting names an installed absolute path, else PowerShell on Windows and `$SHELL` on Unix. The
terminal's font is the app's code stack spelled out (`DM Mono` first): xterm measures a cell on a
canvas, which cannot resolve a CSS variable, so a `var(--…)` family would measure one font and draw
another and space every letter wrongly; the first fit is repeated once the web font has loaded and
whenever the panel's size or the font size changes. On Windows xterm is told a real ConPTY is behind it (`windowsPty: { backend: 'conpty' }`, from the window chrome; no build number is fetched), so it emulates that console rather than winpty. The host learns the shell's real size from the **first** fit: the resize callback is subscribed before that fit (the shell starts at 80x24), so the panel's actual columns and rows reach ConPTY immediately instead of at the next manual resize. When a fit adds rows and the viewport is then above the bottom, it scrolls to the bottom again. **This is the user typing on their own machine:
it is not sandboxed, it is not a model tool, and the agent neither sees nor controls it.** The panel
follows the app theme, uses the app's scrollbar, copies with Ctrl+Shift+C and pastes with
Ctrl+Shift+V (the browser guard lets those keys through inside the panel, where they mean the
terminal's selection and clipboard instead of DevTools), and a right-click inside a terminal opens
the app's own menu with **Copy** (only when something is selected) and **Paste**: Paste reads the
clipboard and goes through xterm's own paste path — the same code and bracketed-paste handling as
Ctrl+Shift+V — into the terminal that was right-clicked. The panel's height is kept per window.
xterm is loaded lazily: a chat that never opens the panel does not pay for it. IPC is
`TERMINAL_OPEN`/`TERMINAL_WRITE`/`TERMINAL_RESIZE`/`TERMINAL_CLOSE` and the `TERMINAL_OUTPUT` push,
which also carries the shell's exit code. A configured `terminalShell` that is not an installed
absolute program refuses to open instead of silently falling back.

**Background processes for the agent.** `start_process` prepares a command exactly like
`run_command` (same approval card, same shell, same environment, same Windows AppContainer or the
stated lack of a sandbox elsewhere) but starts it supervised with no timeout and returns as soon as
the process exists. The approval preview says it keeps running. **A user-created command prefix rule
never covers `start_process`**: a rule is consent for one bounded command, and a process that keeps
running after the turn is a different consent, so the card offers no prefix rule and the stored
rules are not consulted for it. `read_process_output` reads its saved
output by byte cursor (at most 32 KiB per call), `stop_process` ends its tree, and `list_processes`
reports the chat's processes. At most four run in one chat, and the pre-approval check refuses a
fifth. Output goes to the chat's own `output/process-<id>.log` under an **8 MiB cap**; bytes past the
cap are dropped while the pipe keeps draining, so the program is never blocked by us. The journal
records `process_started` and `process_ended` (exit code, whether it was stopped, output bytes), and a
process the previous app run started is written as `process_ended {reason:"app_restart"}` the first
time the chat looks at it — the journal never claims a dead run's process is still running. They end
on stop chat, delete chat, or app quit; survival over a restart is not promised and there is no
detached job, no automatic restart and no reattach. The composer shows a compact "N background
processes running" line with stop. Windows limitation, stated in the tool description and the
approval card: **a server started in the AppContainer cannot be reached from a normal browser**,
because AppContainer loopback needs an administrator exemption and the app does not add one;
watchers, builds and test runners are the intended outcome. Network still follows the per-command
permission: denied unless the card allows it for this exact process.

**File panel and read-only viewer.** A bottom panel whose left column lists the project one folder at
a time through the same `ignore` walker as the native file tools (`.gitignore`, `.ignore`, git's
excludes, symlinks and reparse points refused) with arrow-key navigation, lazy folders and a context
menu (open in viewer, open file, reveal, copy path, mention in the composer). The right column is a
read-only viewer: the whole file when it is at most **512 KiB**, a named "too large" answer otherwise,
a named binary answer, and Shiki's syntax colour with line numbers through the app's own highlighter.
Shiki's line separator is dropped from its HTML: the block line elements already break the line and
the surrounding `pre` preserved that newline, which drew a blank line after every one. A trailing
newline keeps Shiki's own empty last line element (as an editor shows one), and CRLF is normalised by
the tokenizer, so no stray carriage return appears.
Nothing in the panel edits, checkpoints or writes a file; "Open file" and "Reveal" still go to the
operating system's own editor and file manager, exactly like every other file link. The panels'
heights are kept per window, and both panels are rows of the top bar's ⋮ menu, checked while they are
open.

Not verified here: the tests and lints were not run for this delivery, and the app was not started.
ConPTY resizing, terminal copying on a real clipboard, the Windows AppContainer background path and
the xterm panel inside WebView2 are covered only by their code and the fake-terminal tests.



## User commands, skills and the credential store — 2026-10-31

### User commands (W8)

`~/.ai-bridge/commands/<name>.md` holds one command per file. **Global only**: a project or
repository file is never read, so repository text can never become a command the user trusts. The
name is the file's stem and must be letters, digits, `-` or `_` (1–64 characters); an optional
`---` frontmatter block supplies `description`, otherwise the first non-empty line of the body is
used. The body becomes the message text and `$ARGUMENTS` is replaced with whatever was typed after
the name, so `/review the diff` sends the file's text with `the diff` in place of the placeholder.

The native `/` panel lists them under **Your commands**, and the list is re-read every time the
panel opens. Picking one sends an ordinary user message — the transcript shows the expanded text,
not `/<name>`, and the model receives it as the user's own words. A file that cannot run (a name
with a space, a symlink or reparse point, a non-UTF-8 file, a file over 32 KiB, empty, or an
unclosed frontmatter block) is still listed, disabled and with its reason; it never runs. Settings ›
Commands & skills › **Your commands** lists the same rows and offers **Open folder**, which
creates the folder when it is missing.

Limits: commands are read when the panel opens, not watched, so a new file appears on the next
open; the body is sent as typed, with no other placeholder or shell expansion; at most 100 files are
listed.

### Skills (W8)

`~/.ai-bridge/skills/<name>/SKILL.md` is one skill. The folder name is the identity and the
frontmatter must carry a matching `name` and a `description` (up to 1024 characters). The prompt
lists every enabled skill as `- name: description` under a fixed **8 KiB** budget (a skill that does
not fit is left out and named in `prompt_context`), together with one line saying that a skill can
guide the work but cannot grant an approval, skip one or add authority. The model reads one with
the read-only **`read_skill`** tool: it takes a **name**, never a path, so it cannot point outside
the skills folder; a symlinked skill folder or `SKILL.md` is refused, and a file over 48 KiB is
truncated with a reported flag.

A skill is trusted only because the user put it there. It is user text: it cannot widen a tool's
authority, create a permission rule, or skip an approval — the policy in `native/policy.rs` decides
those and never reads a skill. Settings › Commands & skills › **Skills** toggles each skill on
or off; the choice is stored globally in `native-skills.json` (written atomically) and a file that
cannot be read enables **nothing** with a notice, and is never rewritten from the broken read.

`prompt_context` now carries `skills` (the listed ones) and `skippedSkills` (with the reason), so the
transcript shows **Skills loaded: …** beside the project rules.

### Editable system prompt

The compiled-in policy (`native/prompt/base.md`) is the default.
Settings › Agents & models › **System prompt** edits
that message: the text is saved on blur to `~/.ai-bridge/native-system-prompt.md` and replaces only the
first system message of every chat request, for root and child runs, from the next request on. The
project rules, skills, environment, mode and goal messages still follow it. A summary that repeats the
chat's request repeats this text too; the goal check and the serialized summary keep their own instructions. A missing file means the default, so a later release's
default reaches anyone without an edit; **Restore default** or saving the default's own text removes the
file. A file that cannot be read, is empty or is over 64 KiB means the default plus a notice and is not
rewritten until the user saves. It is global and never read from a project. An edit changes what the
model is told, not what it may do: approvals, the sandbox and the policy in `native/policy.rs` do not
read it. An edit also freezes the tool descriptions it holds, so a later release's new tools are not
described until the user restores or updates the text. Claude Code, OpenCode and DeepSeek chats keep
their own system prompts.

### Web search (W8)

The choices live in `~/.ai-bridge/native-web-search.json`: `provider` (`serper`, `exa`, `tavily`,
`searxng` or `off`), and only when they differ from the default `fallback` (another provider),
`scraper` (`builtin`, `firecrawl`, `tavily`, `serper` or `off`), `reranker` (`local`, `jina`, `cohere`
or `off`) and `searxngUrl`. A missing file means **Exa** with no fallback, the built-in reader and the
local ranker, so search works on a clean install without a key, and a file an older release wrote
(`{"provider":…}` and its keys) reads as before. A file that cannot be read, or names anything this
version does not know, means **off** plus one notice in Settings and is never rewritten until the
user chooses; a save from that state starts from off. `off` removes `web_search` from the request's
tool set and from the prompt, and a turn that started with it on cannot run it once the setting
changes (each call re-reads the setting and refuses). Files are written atomically.

A key is per service and optional where the service has a keyless mode: `ai-bridge/web-search/<service>`
(`serper`, `exa`, `tavily`, `searxng`, `firecrawl`, `jina`, `cohere`) in the host's credential store,
or the `keys` object of the same file on a host with no store (mode 0600 on Unix). A search reads only
the keys of the services it uses, and a key is sent only to its own service. The public view has
`keys` (a boolean per service), `hasKey` and the location, a store failure is an error rather than a
silent write to the file, `check_blob` applies, and clearing deletes the key. Settings › Agents &
models › **Web search** offers the provider, the fallback, page reading, ranking, the SearXNG address
when it is used, one key row per service in use with **Clear key** and where keys are stored, and
**Test search**, which runs one fixed harmless query (`ai bridge test`) through the whole pipeline
only when clicked and reports the provider used, the results, the pages read and the notes.

### Hooks (W8)

Earlier this item said hooks were not built because running a command with no approval contradicts
`may_skip_approval`. The user has now decided it: the built-in agent runs the user's own command
hooks, and a hook can only **tighten** authority, never add it. `native/hooks/` holds the whole
subsystem.

`~/.ai-bridge/native-hooks.json` is Claude Code's shape, so an existing block can be pasted in; a
whole settings file works too (its `hooks` key is the block). It is global only: a project is never
read and neither is `~/.claude`, so repository text cannot become a command. `native-hooks-grant.json`
holds the SHA-256 of the exact bytes the user enabled and the install's HMAC of it
(`native/grant_key.rs`), and **a hook runs only while that digest matches and the signature
holds** — the `native-mcp-grants.json` rule: the agent can reach the user's files in some
configurations, so a file it rewrote must not run on its own. Settings' Add and Delete write the file
atomically and move the grant only when it matched before the edit, so an unapproved outside edit is
never laundered by a later click; the one exception is a file that did not exist before the click,
which holds nothing but what the user just typed, so the first Add creates the file **and** its grant.
The panel shows *enabled*, *not enabled yet* (pasted in, no grant at all), *changed outside Settings*
(a grant exists for other bytes) or *broken* with its reason, plus every command, an Add form, Enable
and Delete; Enable is not offered for a broken file. Unknown events and non-`command` handlers are
skipped and listed as "not supported here". A file that cannot be read or parsed, or an invalid
matcher regex, means no hooks at all and one transcript notice — never a partial set and never a
failed chat. Add and Delete write pretty JSON with a trailing newline, so a file the user formatted
stays readable.

A file that exists but will not run is **said in the chat**, not only in Settings: `hook_notice`
carries "Your hooks file changed, so no hook runs until you enable it again in Settings › Behaviour &
permissions." or "Your hooks file is not enabled, so no hook runs. Enable it in Settings › Behaviour &
permissions." (or the parse reason). `for_turn` returns the notice every turn and the loop writes it
only when this chat's journal has no `hook_notice` with the same text, so each chat is told once and a
second chat of the same file is told too. `SessionStart` is only consumed when a hook actually ran,
so enabling hooks mid-session still fires it for that chat.

Events: `SessionStart` (the first turn of a chat in this app run, `startup` or `resume`),
`UserPromptSubmit` (before the turn's first model request), `PreToolUse`, `PostToolUse` and `Stop`.
Pre and post run for delegated children's calls too, so delegating cannot bypass a guard; the other
three are root-only. `PreToolUse` fires **before `executor.prepare`**, because a read-only tool
produces its whole result inside it, and it fires on every path that runs a tool: `update_plan`, the
process tools, the delegation tools, `list_mcp_resources`, `read_mcp_resource`, MCP calls and the
main prepared path. A call refused for malformed arguments or absence from the snapshot fires
nothing.

A hook is the user's own command, started through `cli::spawn` (no console window on Windows, a job
object or process group for the whole tree) with the same shell resolution and clean command
environment as `run_command`, **not sandboxed**, in the chat's project folder. stdin gets one JSON
object and a trailing newline: `session_id`, `transcript_path` (the journal), `cwd`,
`hook_event_name`, `permission_mode`, and per event `source`, `prompt`, `tool_name`, `tool_input`,
`tool_use_id`, `tool_response`, `stop_hook_active`. `${CLAUDE_PROJECT_DIR}` is substituted before
running. The default timeout is 60 s and `timeout` takes 1–600; a timeout and the user's Stop both
kill the process tree. **A cancelled turn runs no further hook and does not go on to the action the
hook was guarding**: every hook call site checks the run's cancel flag and leaves with the loop's
`Err("Cancelled")`, so a killed guard cannot be stepped over. Each stream is kept to 256 KiB and
still drained, so a chatty hook cannot block on a full pipe.

Decoding follows Claude Code: exit 2 blocks with stderr as the reason; exit 0 with `{` is parsed
leniently (`continue`, `stopReason`, `systemMessage`, a top-level `decision` of only
`approve`/`block`, and `hookSpecificOutput.{hookEventName, permissionDecision,
permissionDecisionReason, additionalContext, updatedInput}`), where a `hookEventName` that names
another event discards the event-scoped fields; exit 0 with plain stdout is context for
`SessionStart` and `UserPromptSubmit` only; **every other exit — including exit 1, the most common
way a real hook fails — is a non-blocking error**: the row says *The hook exited with code n.* plus
the first part of its stderr and `decision:"error"`, and the turn continues. A guard that fails,
times out or cannot start therefore does not stop the action; only exit 2 or a deny does. Hooks run
serially in file order and merge `deny > ask > allow`, with block reasons joined and capped at 10 KiB
on a character boundary (the same marker as context) and contexts in order (10 KiB per message,
marked truncated). Matchers are `matcher.ts` in `claude` mode: absent, empty or `*` match everything,
a pure `[A-Za-z0-9_|]+` pattern is exact alternation, anything else is an unanchored regex; events
without a subject ignore matchers.

Hooks can only tighten. `allow` never skips an approval card, a session grant or the sandbox; `ask`
forces the card even over a session grant or a prefix rule, and on a tool with no card (any
read-only tool) it fails closed as a denial that says so; `updatedInput` and `continue:false` are
recorded as ignored and never applied; a `SessionStart` block has no effect and is recorded as a
warning ("A SessionStart hook cannot block; its result was ignored."). A denied call answers the
model through the normal `tool_result` with `isError:true` and `outcome:"not_started"`, and a
`PostToolUse` block leaves the result intact and adds feedback. A blocking `Stop` becomes one more
step and `stop_hook_active` is true on the next `Stop`. The hook is asked again after the eighth
block of a turn; only a ninth block ends the turn, with a visible notice, so a hook that has stopped
blocking is honoured. Each extra step counts against the request budget.

Three journal events carry the outcome: `hook_run` (one bounded row per run: event, command, matcher,
decision, exit code, duration, timeout flag, `systemMessage`, 500-character stderr and stdout
summaries, and a `warning` for ignored fields), `hook_context` (the text that reaches the model) and
`prompt_blocked` (a `UserPromptSubmit` block). `compaction::context` projects `hook_context` as
clearly delimited system text naming the event and saying it came from a hook and not from the user
or the provider, so it survives a resume and compaction; it is buffered while a tool group is open so
a tool result never loses its place. A turn whose prompt was blocked is left out of the provider view
entirely — its user message, its attachments and that run's `hook_context` — so a prompt a hook
blocked cannot leak into the next request; the transcript still shows the user's own bubble. The
transcript shows one compact row only for a block, denial, `ask`, failure or added context, worded
for its event (`Hook blocked this: …`, `A hook gave the agent feedback: …` for `PostToolUse`, `A hook
asked the agent to continue: …` for `Stop`); a hook that succeeded and said nothing leaves no row.

Settings › Plugins & hooks › **Hooks** holds the panel; `native-hooks.json` and
`native-hooks-grant.json` are in the data-directory table in `CLAUDE.md`/`AGENTS.md`. The feature is
documented in `docs/features/072-hooks/en.md`.

Limits: only `command` handlers, only these five events, no matcher aliases, no live reload inside a
turn, and the file is read once per turn start. Not verified for this delivery: the tests and lints
were not run here, the panel was not opened in the real app, and the Windows PowerShell path was not
exercised on a real machine.

### The credential store

`apiKey` used to sit in `native-provider.json` while Settings said "Stored privately", which on
Windows is only file ACLs. The key now has a store the host decides on: on Windows, **Windows
Credential Manager** through `CredWriteW`/`CredReadW`/`CredDeleteW` (`windows-sys`, feature
`Win32_Security_Credentials`) under the target `ai-bridge/native-provider/<profile id>`; elsewhere
the provider file is the only place the app can keep one, in a file only the user can read (0600 on
Unix). `trait CredentialStore` lives in `credential_store.rs`; `DesktopHost::credential_store` picks
the platform answer and `RecordingHost` returns an in-memory fake, so no test touches the real store
or a real key.

- **New keys** on Windows go to the store. If the store refuses, the save fails with that reason and
  the key is **not** written to the file.
- **Reads** check the store first and then the old `apiKey` field, so a key an earlier release left
  in the file keeps working.
- **No automatic migration and no deletion behind the user's back.** Settings shows one action,
  **Move key to Windows Credential Manager** (only when the file holds a key and the host has the
  store). It writes the key, reads it back, compares, and only then rewrites the file without the
  field; on any failure the file is byte-identical to before. Clearing a key deletes it from the
  store as well.
- Settings states where the key really is: **Stored in Windows Credential Manager**, **Stored in a
  file only you can read** (0600), **Stored in a file in your profile** (the old Windows field), or
  **From environment: X**. A store that cannot be read says so instead of claiming a key is gone.
- A credential is never in a public profile view, a push, a log or a journal; tests pin that.

Limits: the Credential Manager blob is bounded by Windows (a very long key can be refused, and the
save then says so); on Linux and macOS a leading `L`/`r` difference in file ownership is still the
user's account, not a separate store; deleting a whole profile removes its stored key best-effort
after the file is saved.

### Checkpoints and commands

The file checkpoints' ledger records only what the file tools wrote. What a shell did can be restored
only as far as the turn's workspace snapshots saw it, which is regular files in a Git work tree (see
"File checkpoints"); everything else a command touched stays as it is, and the checkpoint and restore
dialogs say which is which. A user command is message text, not a shell command, so it has no side effect of its own.

Not verified for this delivery: the tests and lints were not run here, the Windows Credential Manager
path was not exercised against the real store (the fake is what the tests use), and no live gateway
or real skill/command folder outside a temporary fixture was used.

## Automatic recovery of a native turn — 2026-11-02

A native turn goes on through provider failures that time can fix, with the kinds, limits and delays of the CLI path (`recovery::api_failure`, `native/turn_recovery.rs`). What each path does:

| Situation | CLI adapter | Built-in agent |
|------|------|------|
| Failure before the first response byte | The CLI's own retries | `provider_retry`, four attempts (unchanged) |
| Those retries give up, or the stream breaks off | `ApiRecovery`: sends `AUTO_CONTINUE_PROMPT` to a resumed CLI | `provider_recovery`: **the same request is sent again**; network 8 attempts (2 s to 30 s), server 6 (5 s to 60 s), rate 4 (60 s, a longer `Retry-After` is honoured), 12 altogether |
| Attempts run out | `SERVICE_ERROR` with `API_RECOVERY_STOPPED` | The same banner, plus the `error` row with the provider path's text unchanged |
| Context overflow | Compaction, then continue | Compaction, then the same request (unchanged) |
| Compaction hits an outage | Retried by the machine | Retried through the same attempts; a refusal still fails the turn |
| Context fills up | The budget's threshold | `trigger:"threshold"` at 75% of a known window (unchanged) |
| Reply cut off by the output limit | Compaction, then `OUTPUT_CONTINUE_PROMPT`, 3 attempts | `auto_continue` with `OUTPUT_CONTINUE_PROMPT`, 3 attempts, then `response_truncated` |
| Tool call cut off | Not applicable | `not_started` result, the model resends (unchanged) |

Decisions where the built-in agent differs from the CLI path:

- **The same request, not a "continue" message.** The CLI has to be asked to go on, because the partial reply is in its own transcript. A native attempt that failed left nothing in the provider view, and no tool ran, so resending is exact. Its partial text stays in the journal as `text_delta` events; the transcript drops the row when `provider_recovery` names its `messageId`.
- **Attempts count consecutive failures.** The CLI counts one cycle per user message. A native turn can make 300 requests, so a completed response starts the counts over, and a provider that fails on every other request keeps being retried only while it keeps answering.
- **No compaction for a cut-off reply.** A summary loses detail, and a reply that outgrew the output limit says nothing about the context. The threshold still compacts a context that is really full.
- **A chat with a working goal waits as it did.** The goal's own wait holds no queue slot, so its turns end at the first failure and the goal starts the next one (`goal_waits`).

The wait is an app-owned `provider_recovery` event (`phase:"waiting"`, with `kind`, `attempt`, `maxAttempts`, `delaySeconds`, `retryAt`, `purpose`, `messageId` and the error), and `API_RECOVERY_STATUS` drives the same line above the input as on the CLI path: `waiting`, `continuing`, then `idle` when a response completes or the turn ends however it ends. Stop ends the wait, and so does a change to the turn's MCP authority. A delegated child recovers too, and each attempt counts against its request budget; it shows no banner, since its parent gets the result. `auto_continue` projects as a `user` message right after the partial text and draws as the "Resumed where the reply was interrupted" line, because its content is the known prompt.

Not added, on purpose: the CLI's refusal before sending a message larger than the whole window (a native provider's overflow refusal already leads to compaction), and `AUTO_RESUME` at a usage limit (it reads Claude's own limit message with its reset time, which an arbitrary gateway does not have). A rate failure is retried as above. There is no setting, as on the CLI path.

## A turn without limits — 2026-11-02

**User decision:** a built-in turn must be able to run for days on one message: API errors, rate limits and budget errors must not stop the work. This supersedes the request budget, the attempt limits and the "one automatic summary per turn" stated in the older sections of this document, and the child and group ceilings under delegation. Those sections stay as the record of what they decided.

| Was | Now |
|------|------|
| `requestBudget` 1–300 per turn, then `turn_budget_exhausted` | The loop has no bound. The setting row is gone; a stored value stays in the profile and limits nothing. Old journals still show their `turn_budget_exhausted` and `budget_exhausted` |
| Network 8, server 6, rate 4 attempts, then `SERVICE_ERROR` | `provider_recovery` repeats with the same delays and no `maxAttempts`. `provider.rs` keeps its own four attempts inside each request |
| An error was retried only if listed | Everything is retried except `REFUSED` (400, 401, 404, 405, 413, 415, 422) and redirects, which a wait cannot change. Any other `Provider …` error counts as an outage, except context overflow and a response that broke a request's own rules |
| 300 s total request timeout | No total timeout; a stream that sends nothing for 300 s is a broken stream |
| 3 output-limit continuations, then `response_truncated` | `auto_continue` repeats. Old journals still show the notice |
| Four invalid tool calls ended the turn | The model gets the error each time |
| A repeated tool call ID ended the turn | The next provider message gets `call_<uuid>`; `provider.raw` keeps what was sent |
| Parent over 96 requests could not delegate; children limited to 8/32 by default, 256/1,024 at most, 16 per turn, 1,024/4,096 and 1 GiB per group | No shared or default limit; a parent may still set `max_requests` and `max_tool_calls` on a child, and 1,024 children per root turn and the 2 MiB per-request context of a child remain |
| One automatic summary per turn, at least three complete turns | See below |

**Summaries inside a turn.** The old plan cuts at the end of a complete turn and keeps the latest two turns and the open one verbatim, so a single long turn had nothing to cut and died at its first overflow. `plan_for_running_turn` tries that plan, then `plan_within_turn`, whose cut is either a turn's end or a `tool_result` that closed its group with no pending permission and no running child. It keeps the newest place that leaves a quarter of the context bytes verbatim, which also leaves the summary request room in a full window; when no place keeps that much it takes the oldest. The events carry `withinTurn:true`, and `validate` checks such a commit against the same plan, so a journal without the field reads exactly as before.

`project` adds the `turn_started` content of a turn the cut falls inside, after the summary, so the request stays word for word and a provider that wants a user message first gets one. Old cuts are turn ends, so their projection and `sourceContextSha256` are unchanged.

The threshold path and the overflow path no longer stop after one summary. The overflow path repeats until a request fits or nothing new can be covered, and each commit must move the cut forward, so this ends. A running child writes to the journal, so overflow joins the undelivered children first and the threshold path waits for `quiet()`.

A cut can pass a record whose outcome is unknown. Its notice is pinned outside the summary as before (`notices`), and only `plan_within_turn` does this; the user's own compaction and whole-turn plans keep refusing, as `native_mcp_unknown_result_does_not_resolve_intent_or_allow_compaction_past_notice` pins. The choice was stopping a days-long turn for good or letting a pinned notice stand in for the verbatim record.

**What still ends a turn:** Stop; a refusal; an overflow with nothing left to cover, which is a single request larger than the window; a summary the model did not write usably (over 64 KiB, or not smaller than what it replaces); a child's own limits; a Stop hook's ninth block; a changed MCP authority.

**What it costs.** An unbounded turn spends without bound until Stop, and a wrong endpoint looks like an outage. Nothing here limits the journal: every request re-validates it, so a very long turn gets slower to start each request and holds its records in memory. That has not been measured at the scale of days and is the first thing to look at if such a run slows down.

**Not changed:** the CLI adapters keep `ApiRecovery` and their limits, because the CLI owns its own loop. A chat with a working goal still ends its turn at the first failure and waits on the goal's timer.

**Collected steps.** `groupStepRuns` skips a native reply with blank text, which stays in the journal, so calls of consecutive replies form one run; before this every native run had one step and drew as its own row. `StepRunSummary` holds counts and the distinct paths read and edited, and `StepGroup` writes them in a fixed order and stays folded unless the reader opens it, also while running or failed; approvals are drawn above the composer. Wait notices are one row at the end of the chat (`native-wait-notice`) that the next reply removes, and the journal keeps every attempt.

## Computer use on the built-in agent — 2026-11-02

The `computerUse` setting now also gives a built-in chat the screenshot, mouse and keyboard tools. The program is the helper the adapters get (`ai-bridge-agent-tools computer-use-mcp`), spawned over stdio, since the helper crate depends on the core and the core cannot link it. It speaks through the native MCP path (`native/mcp/computer_use.rs`), so each call has the exact approval card, "Allow this tool for this chat", schema validation, `tool_intent`, journal record and unknown-outcome stop of any MCP call.

- **The authority is global.** A built-in chat reads `computerUse` from `~/.ai-bridge/settings.js` only: repository text never becomes authority, so a project value cannot turn it on, and Settings disables the row on the project tab under this agent. It is on by default since 2026-11-03, by the user's decision: a missing key means on and any value but `true` means off, while a missing or unreadable file means off. The helper is not an entry of `native-mcp.json` and does not appear in the MCP server list.
- **A running turn follows the setting.** The turn's validity check, which a stored server answers from its file, reads the setting for this server; turning it off cancels a pending card and stops the turn. A settings file that cannot be read for a moment does not.
- **Where it is not.** Plan mode only reads, and a delegated child's card is about its worktree, so neither gets the tools or starts the helper. Turning the setting on with the helper missing fails the turn with the same message as the CLI path instead of running without a screen.
- **Screenshots.** Each image moves out of the response to the session's `images/<sha256>.<ext>`, the same store and checks as an image attachment, before the `mcp_response` record is written; the record keeps `{type, fileName, mimeType, path, sha256, bytes}` in the block's place. This is the one edit of an MCP original, recorded here as a decision: a long turn takes hundreds of screenshots of a megabyte or more, the journal is read whole, and the bytes stay fully reachable through the record. `tool_result.content.images` names the same records, and the tool card draws them through `GET_NATIVE_IMAGE`.
- **What the model sees.** After the closed tool group, a `user` message holds the group's screenshots, labelled as screen content and not instructions (a tool message cannot carry an image on every protocol). Only the newest three in the view are pictures; older ones are a one-line placeholder. A summary's source and a goal check see the placeholder too, so a summary hash never depends on a file. A model without image input (`imageInput` off, or `textOnlyModels`) gets `--text-screenshots`, as on the CLI path. A fork copies the screenshots, newest first, up to the 40 MiB of attachments; one left behind costs nothing the model still reads.
- **Limits that remain.** One response is bounded by 16 MiB; the connection's total limit is lifted for this server only, since many screenshots are normal. The helper starts once per turn. There is no sandbox: the actions run as the user, outside checkpoints, and a restore cannot undo them. Two chats running at once share one mouse.

### Verification

`bash ./scripts/build.sh desktop-test`, `wv-test`, `desktop-lint` and `wv-lint`; the loopback gateway drives a stream that breaks off, attempts that run out, a summary that breaks off and cut-off replies, and a stdio fixture stands in for the helper. Not verified: a real desktop being driven through the real helper by a real model, and live gateways.

## Handing the computer over, the frame and steps per reply — 2026-11-02

- **`computerUseFullControl`, global only.** `mcp_call` reads it for every call of the app's own server through the same global-file reader as `computerUse`, so a project value counts for nothing, a missing key means no card (on by default since 2026-11-03), a file that cannot be read means a card, and turning it off holds from the next call. The call emits `permission_granted` with `scope:"setting"` and its full preview, so the journal keeps what ran and why no card did. A hook's `ask` (`force_card`) still brings the card. The adapters are not touched: there the CLI's or harness's own permission mode decides, and the row is disabled.
- **The frame belongs to the helper, not the core or the Host.** `win_frame.rs` in `ai-bridge-agent-tools` draws four layered, click-through, no-activate, topmost windows per monitor (one per side, so only the frame's pixels are in memory), per-pixel alpha through `UpdateLayeredWindow`: a 14 px graphite band, a 2 px ivory line, a 20 px shadow and inner corners of the shadow's radius, scaled by the system DPI. The blink changes only `SourceConstantAlpha`, from 0 to 255 and back over 1200 ms, so no pixel is redrawn for it. They are left out of captures with `WDA_EXCLUDEFROMCAPTURE`; `window_layout` skips the class. It comes on at the first `tools/call` of any agent, stays on for 30 s after the latest one, and dies with the process, so a turn's end or a crash cannot leave it behind. `Driver::show_agent_in_control` is a no-op on Linux and macOS for now.
- **What was measured.** In a release build through the real helper and the real journal, with no model delay: a screenshot 150 ms (capture about 60, scaling about 70, PNG about 3), `cursor_position` 1 ms, 3 ms between calls of a batch. Mouse and keyboard calls have no delay of their own. So speed comes from fewer model replies, not from the driver: the system message asks for several tool calls in one reply when the screen already tells the next steps, and they run in order. `screenshot` and `window_layout` wait out the rest of 250 ms after an input, so the last call of such a batch shows its result. JPEG would cut the upload (three PNGs of about 530 KB go with each request) but costs text legibility; it was left out.

## Bypass mode — 2026-11-02

`Run::bypass()` is true for `mode == "bypass"` on the root or the parent, unless plan mode holds. It takes the place of a session grant, so it goes through `policy::may_skip_approval`, and `force_card`, `.git` paths and hard-linked files still bring a card. `permission_granted` carries `scope:"mode"`, and for a command on Windows `network:true`, because the card's checkbox is otherwise the only way to get network; the sandbox itself stays. MCP tool and resource calls skip their card the same way; MCP sampling keeps its own. The system message states the mode, and hooks read `permission_mode: "bypassPermissions"`.

- **Authority.** The mode comes only from the composer: the webview does not use `configuredInputMode` for a native chat, so a repository's `permissions.defaultMode` cannot set it. Since 2026-11-03 a native chat with no mode of its own is in bypass, the app's default by the user's decision; a native session reports no `lastReportedMode`, so a reopened chat is back at bypass. Claude Code's `disableBypassPermissionsMode` is not read for a native chat, and Settings no longer has a switch for it.
- **Mid-turn.** `set_mode` applies from the next call, and an open card stays. Delegated children read the root's mode through `parent_mode`.

## Steering a built-in turn and a window that does not respond — 2026-11-02

**Steer.** `STEER_QUEUED_TASK` works on a built-in chat through `Steering::for_next_turn`. The limiter moves the message to the front of its session's waiting messages and keeps it a waiting message, so Stop and Cancel still end it and a failed request leaves it queued; `NativeRuntime::steer` sets `Run.steered`. The run returns `Ok` at its next boundary: before a model request (`gives_way`), or during one (`given_way`, a `select!` arm that drops the stream without touching the cancel flag). The turn ends `completed`, `release` pumps, and the message starts as an ordinary turn.

- **Why a next turn and not a message inside the run.** One `turn_started` is one run: compaction's turns, fork, checkpoints, search and the index all rely on it. Attachments, hooks and checkpoints then need no second path. The CLI adapters still write into the running turn, as the CLI defines it.
- **What waits.** A tool batch in flight, its approval cards included, because every tool call needs its result; and delegated results the model has not seen (`undelivered`), because this run delivers them. A pending approval therefore holds the steer until it is answered.
- **What is lost.** Partial text stays on screen through `text_delta` but is not in the next request, the same as Stop.
- **Goals.** `goal_after_turn` neither judges nor pauses a steered turn; the next turn does.
- **Refused.** A message starting with `/` (the same `validate_steering_message` as the CLI path), and an owner that is not `running` (a parked turn waiting for children).

**`window_layout`.** UI Automation asks a window's thread and waits as long as that thread does, and the old reader asked every top-level window through `FindAllBuildCache` over the root, so one window that was not responding held the read past the 60 s MCP limit while `screenshot` worked. The reader now lists windows with calls that send no message (`EnumWindows`, `IsWindowVisible`, `DWMWA_CLOAKED`, `InternalGetWindowText`, `GetClassNameW`, `GetWindowThreadProcessId`) and asks only the chosen one. `IsHungAppWindow` answers `isNotResponding` without asking it. The read runs on its own thread under budget + 4 s, because the 8 s budget is only checked between calls: past that the tool answers an error and the thread is left to its call. The list differs slightly from UI Automation's: on the test machine it held one more process. The toolset snapshot's routes now carry `serverName`, so a running row reads `Computer use · window_layout` and not the server's id.

### Verification

`bash ./scripts/build.sh desktop-test`, `wv-test`, `desktop-lint` and `wv-lint`. A test window whose thread never pumps stands in for a hung application; `native_steer_*` drive a real open HTTP stream, an approval and a goal on the loopback gateway. Live, with the debug app, a mock gateway and the real helper: before the fix `window_layout` gave no answer in 90 s with such a window open, and after it answers in 0.02 s and the turn finishes; **Send now** during a slow stream started the second message within a second with no error. Not verified: a real model, and the exact machine state of the original report (its journal was not available, so the hung window is the cause reproduced here, not one read from that chat).

## Questions, patches, titles and agent files — 2026-11-02

### `ask_user`

A read of the user, not an action: it has no effect to approve, so it skips the prepare and approval path and runs from its own branch in the run loop (`native/question.rs`). `parse` normalises the call (1-4 questions, 2-4 unique options; an `Other` option is refused because free text is always allowed) into the shape the existing question card draws, and the preview of an ordinary `permission_requested` carries it, so a reload restores the card by the same rule as a permission card: while its run is active. `TOOL_RESPONSE` with `answers` routes to `answer_question`; an `approved` answer without answers is refused, so a stale approval path cannot answer a question. A decline returns a tool error with the user's reason.

The wait selects on cancel, the answer and `window_gone`. A goal turn with no attached window gets a tool error at once telling the model to decide by itself and note the assumption. A window that leaves mid-wait ends it after `SESSION_CLEANUP_GRACE`, so a reload does not count. An ordinary turn with no window keeps waiting, as a permission card does: a user started it and can reopen the chat. A child has no `ask_user`: its cards are answered from the parent's task control, which carries no text.

### `apply_patch`

`native/tools/patch.rs`. Validation runs over the whole list before anything is proposed: each entry goes through `files::prepare` (the edit and write tools' own checks), and a later edit of the same path goes through `PreparedFile::replace_next` on top of the earlier one, so a file with several edits is one proposal and one card row. Any error refuses the whole call with a per-file list and no card. Paths under `.git` are refused outright, so the executor's `git_metadata` check stays one per action.

`execute` checks every file's base again, then writes in order through `files::execute`, which means `prepare_mutation` / install / `finish_mutation` per file, the same as a single edit (`apply.rs` set the precedent for several mutations under one tool call). A `checkpoint_recorded` per file refreshes an open dialog. A failure before the first write is an ordinary error. A failure after one returns `{error, written, notWritten, inspectionRequired: true}`, which the loop records as a terminated, error result rather than an interruption, and the webview marks only `written` as applied. An uncertain ledger error keeps its prefix, so a process death is handled as for any other write. The rule-target check covers every file of the patch, and the Edits session grant applies. The webview draws one row per file with synthetic ids `<toolCallId>#<index>`; the journal has one call.

### Generated titles

`native/title.rs`. Once per new root chat, after the first `provider_message`: `provider::stream_for` with no tools, purpose `title` (one attempt, strict), `reasoningEffort` lowered only when the profile sets the field, a 60 second limit. Failure is one log line. The frames are not journaled, because the task may outlive the run and the journal has one owner of its sequence numbers. `store.set_title_if_absent` creates `title.txt` with `create_new`, so a title the user typed meanwhile stays and a generated one is later replaced by `rename` as usual; `sessions.broadcast_to_all(SESSIONS_UPDATED)` tells every window. `generateChatTitles` is read from the global `settings.js` only; a file that cannot be parsed means no request, since it costs one nobody asked for by name. The default in the code is `!cfg!(test)`, because loopback tests script each request of their gateway.

### Agent files

`native/agents.rs`, modelled on skills: `~/.ai-bridge/agents/<name>.md`, `native-agents.json` for the off list, global only. Anything that could change what the agent may do and cannot be read exactly refuses the file (`read_only: yes`, a bad tool name, an unclosed frontmatter). `delegation::definitions_with_agents` adds an `agent` enum to `delegate_task` for the root only, and with no agent the schema is byte for byte the old one, so the catalogue and its cache do not move. Files are read once per root turn for the tool, and again at launch, so a file turned off mid-turn refuses with the same answer as a name that never existed.

The child gets the instructions in its seed, above the task, as the user's words: they direct the work and cannot change the authority sentence before them. `read_only` joins the launch's flag and plan mode. `tools` is applied by `narrow_to_agent` after `connect_turn`, over the definitions and MCP routes, then `seal()`; the run loop's existing refusal of anything outside the snapshot is the enforcement. It only narrows: tools a child never has stay gone. The agent's name is on `delegation_task_accepted`, not on the task record, whose shape is validated.

Broken files share one `hook_notice` per distinct text per chat, the same dedupe as a broken hooks file. The event's name is historical; it is the runtime's generic notice.

### Verification

Loopback tests drive the real run loop and child launch (`agent_file_tests`, `title_patch_tests`, `question_tests`), with unit tests in `native::agents`, `native::title`, `tools::patch` and `native::question`; `wv-test` covers the question card, `usePendingNativeQuestion`, `nativePatch`, the settings panels and the catalog. No real provider was used.

## Headless runs, one chat as one file, and what happened with nobody there — 2026-11-03

### `ai-bridge-agent-tools run`

`ai-bridge-agent-tools run --cwd <dir> [--session <id>] [--json] [--mode ask_before_edit|plan|bypass] <prompt>` executes one built-in turn from a console, in the same `~/.ai-bridge` and the same journal as the app (`native/headless.rs` in the core, `src/headless.rs` in the helper crate). stdout has the final text, or with `--json` every engine event as one JSON line. stderr has the chat's id, what was declined and errors. Exit codes: 0 completed, 1 did not (an error, a stop, a chat another process holds), 2 a wrong command line or a `--session` that is not a built-in chat of that folder.

`HeadlessHost` is a `Host` with no windows: everything that needs one answers `this host has no windows`, notifications go to stderr, no file is watched (the watch serves the review window), and keep-awake stays the trait's no-op, because the desktop's lives in the app crate. No goal is resumed, because `Services::start` does not run. A chat that is working on a goal is refused: the app goes on with it by itself. A first turn refused before its first record (no provider, say) leaves no empty chat. The generated title is a side request that may not finish before the process ends; the chat then keeps the title from its first message.

Without a window nobody can answer a card, so `NativeRuntime::set_unattended` makes `emit` decline every `permission_requested` the moment it is recorded, with a reason that tells the model to finish what it can and say what was left undone. All cards pass through that one event (tools, `ask_user`, secrets, MCP, sampling). `--mode bypass` is the user's own choice on their own command line, as in the composer; `plan` stays read-only. MCP's declined result keeps its own wording (`The user declined this MCP call`) and does not carry the reason. Turns are journaled with `origin: headless`.

The helper crate already depended on `ai-bridge-core`, so nothing new is linked in. Using the whole runtime took the release sidecar on Windows from 7,891,456 to 23,823,360 bytes (thin LTO, stripped), because dead-code elimination had kept most of the core out of it. That is 16 MB more in the installer before compression. This is not a public contract, so the Distribution section does not list it.

### One writer per journal

The single-instance rule covers the app, not the helper, so a lock file sits next to each journal: `store/writer.rs` holds `journal.lock` from `Store::open` until the last `Journal` of that chat in this process is dropped (a share mode of delete only on Windows, `flock` elsewhere). The operating system releases it when the process dies, so there is nothing stale to clean. A chat another process is writing answers `Another AI Bridge process is running this chat`. The app holds a chat during a turn or a short open, and an idle window does not lock it. A headless run holds it for the whole run, and delete and export take it too. Cross-process effect leases do not exist: two processes on two different chats in one folder are not serialized against each other the way two chats in one process are.

### Export and import

`native/transfer.rs` writes one built-in chat as one JSON file (`format: ai-bridge-native-chat`, `version: 1`) with the journal's own lines, the title and the attachments the journal names (`images/<sha256>.<ext>`, `files/<sha256>.txt`). The ⋮ menu has both actions (`EXPORT_NATIVE_CHAT`, `IMPORT_NATIVE_CHAT`, through `Host::pick_save_path` and `Host::pick_files`). Not in the file: provider keys, saved tool output (a path a tool result names then points at nothing), checkpoints, retained worktrees and child chats. Export refuses a running chat, a child and a chat over 512 MiB. It also refuses a chat whose journal, title or text attachment holds the API key or a custom header value of a saved provider profile, as it is or in base64: the bytes are not edited, so the user decides what to do. Image bytes are not scanned.

Import treats the file as data from somewhere else. It checks the format and version, every line, the journal's own validation, each attachment's name, encoding, hash, size and that the journal names it. It then makes a new id under the project the user picks, staged in a hidden folder that is renamed last, so nothing is overwritten and a failed check leaves nothing. Three things a journal could use to steer the app are dropped or stopped: `prompt_prefix` (it would sit in the system position; the next turn builds one from this machine's rules), `delegation_*` records (with the summaries that cover them, as in a branch), and a goal being worked on, which arrives stopped. The chosen model is not carried over. A `chat_imported` record closes the imported history. A summary and the transcript still hold what the other machine's chat said, and the model reads it as history.

### Image size before the upload

`native/image_limit.rs` refuses an image over the limit before a turn starts (in `admit_native`, before the send is acknowledged) and again in `execute_owned`, naming the file and both sizes. For a model named `glm-*` the limit is 5,000,000 bytes, the smaller reading of Z.ai's documented "under 5M per image". Other models keep the 10 MiB the store and the provider view already enforce, stricter than a new 20 MiB default would be, because a larger image would be stored and then not sent. The documented 6000 x 6000 pixel limit and the format list (jpg, png) are not checked: a refusal for those comes from the provider.

### What was declined with nobody there

A goal's question with no window and every card of a headless run write one `unattended_decline` record (`toolCallId`, `name`, `target`, at most 200 characters from what the card showed). `UnattendedDeclines` above the composer lists up to five since the user last sent something themselves, with a count of the rest and a dismiss. A goal with a window open keeps waiting for its card as before, so that is not a decline. The list reads the loaded journal rows, so a very long chat that has not loaded its older pages can show fewer.

### First-time notice of a folder

The first built-in turn in a folder with a root `AGENTS.md` or `CLAUDE.md` records `project_rules_notice` with the files that reached the prompt, and the transcript shows one line with links that open them (`OPEN_FILE`). `native-seen-folders.json` remembers which folders have said so. A folder with no rule file is not remembered, so a `git pull` that brings the first one still tells the user. A later change to a rule file says nothing. It does not block, it changes nothing that is loaded, and it does not reach the model. A list that cannot be read shows nothing and is left as it is. Two processes at the same moment can show the notice twice.

### Replayed traffic and the live runner

`native/replay_tests.rs` serves raw bytes from `tests/data/native_replay/` through a loopback gateway with chunked framing, cut in pieces the test chooses: whole, fixed sizes, every byte, or between the CR and the LF of a CRLF copy, plus a pause inside a multi-byte character. The fixtures are **written from the provider's documentation, not recorded**, and the folder's README says so. `record_provider_fixture` in `live_eval_tests.rs` is ignored and run by hand: it writes one reply's body and a small description, never a request header, and fails the write when the key appears as it is or in base64.

### Verification

Rust: `native::transfer`, `native::image_limit`, `native::folder_notice`, `native::store::writer`, `replay_tests`, `question_tests`, `live_eval_tests` (the two live ones stay ignored and were not run), and `tests/headless_run.rs` in the helper crate, which starts the real binary for the usage and lock cases. Not verified: any live request, so GLM-5.3-Flash's real framing, the status and body of error 1261 and the real image limit are from documentation or assumed; the app's own dialogs and the ⋮ rows in a running window; the happy path of `IMPORT_NATIVE_CHAT` through two real pickers (the recording test host answers both from one list, so the handler's cancel and the core's import are tested apart); the lock on Linux and macOS.

### Summary in place, cache key, side model and the wire seam

**Summary in place.** `compaction::summary_in_place` sends `context::messages_through` (the chat turn's view up to the cut, with the screenshot choice taken over the whole view so the bytes repeat), the custom system prompt when there is one, the frozen prompt, the recorded tool definitions and one last system message. The reply is strict like any summary, so `tool_calls` or `function_call` fail the request and nothing can run, and a reply with none of the summary's headings at the start of a line is not committed. A refusal, a tool call or such a reply puts that endpoint and model in a set for the process and the serialized form answers (`summary_of_source`, with its size ladder). A context overflow goes to the serialized form for this summary only. An outage returns to the caller, whose recovery waits it out. `sourceContextSha256` still hashes the same `context::source`, so `validate` and older chats do not change. Changing `prompt/base.md` does not disturb them either: `source` leaves that message out and the before/after byte counts are read from the journal.

**Cache key.** `provider::stream_chat` and `stream_summary` send a 40-character SHA-256 of the chat ID as `prompt_cache_key`, on a wire whose `cache_key_field` names one, and as `x-session-affinity` and `x-session-id`. HTTP 400 or 422 drops it once, within the attempt limit, and a success without it records the endpoint in `REFUSES_CACHE_KEY` for the process. `promptCacheKey:false` on the profile turns it off; a loopback test gets it only by setting `true`, because each refusal costs one more scripted reply. Titles, goal checks and sampling carry no key.

**Cache markers on the OpenAI wire.** Every request marks the last tool, the first and the last system message before the conversation and the last conversation message with content; plain text becomes one block to carry the marker. A 400 or 422 drops them through the same path as on the Messages API. Since 2026-11-03 this is always on, by the user's decision; the `cacheMarkers` profile switch is gone and a stored value is ignored. Unit tests keep the old switch so the unmarked bytes stay pinned literally.

**Side model.** `sideModel` and `summariesUseSideModel` on a profile (`Profile::for_side_request`, `for_summaries`). A new profile starts with `GLM-5.3-Flash-Low` (`DEFAULT_SIDE_MODEL`), the user's gateway's cheaper model; a copy of a profile keeps the source's, even when the source cleared it. Titles and commit messages use the side model when set; a failed commit message asks the profile's own model once. Summaries use it only with the switch, in the serialized form, and any failure falls through to the chat's own model.

**Wire seam.** `native/provider.rs` holds what every protocol shares: retries, limits, cancellation, the stream loop and the assembled reply. `trait Wire` is what differs (auth, request shape, frame meaning, usage merge, cache markers, cache key field, late system messages), one file each in `native/provider/openai.rs` and `anthropic.rs`, chosen in `wire()`. A new wire is one file, one line there and its name in `config::PROTOCOLS`. `the_bytes_of_a_request_stay_as_they_were` pins both wires' request bytes, written against the code before the split.

**Monitor.** `GET_NATIVE_MONITOR` (`native/monitor.rs`) answers the Settings page of the same name: chats running and the latest few, turns, provider retries and waits, cache share, goal state, journal size, last errors, the queue, MCP servers by name and state, background processes. It collects nothing: the live part is what the runtime holds and the history is the journal, read incrementally with a place per journal kept in memory, with a time budget per poll (`scanning` says when it ran out). MCP `config`, provider profiles and keys are not in the answer. A wait counts only while a run is behind it.

## Turn inspector — 2026-11-05

One turn of a built-in chat as an ordered list of model requests, tool calls and other steps, with totals ([doc 144](../features/144-turn_inspector/en.md)). Three read-only requests, none of which reaches the Host or the refusal list for a paired device: `GET_NATIVE_TURNS` (the picker: `seq`, `runId`, `timestamp` and an 80-character label of each `turn_started`, newest first, at most 500, `turnsOmitted` counts the rest), `GET_NATIVE_TURN_TRACE` (`native/turn_trace.rs`) and `GET_NATIVE_TURN_RECORDS` (1 to 64 `seq`s of one turn).

**Reading one turn.** `Store::turn_range` (`native/store/pages.rs`) returns the byte range of the turn that starts at a `turn_started` `seq`, from the map in `journal-pages.json` up to the next turn; a journal that fits in one page has no map and comes back whole, and the reader finds the turn by its `seq` and stops at the next `turn_started`. The trace reads the range line by line, parses only lines that hold a needle (`"turn_`, `"provider_`, `"usage"`, `"tool_`, `"permission_`, `"error"`, ...) into a small struct that skips every other field (a `provider_frame`'s `provider.raw` is never held; a tool result's `content` is kept as the text it was written in, so `resultBytes` is exact), keeps only the turn's `runId` and folds them: a `provider_request` opens a request step (retries, first frame, usage with the last value of each field winning, the `provider_message` that answers it), a tool call is made by the first record that names its `toolCallId` (the approval pair, `tool_started`, `tool_result`; a result with no intent, such as a call refused for invalid JSON, is a `not_started` step of its own), and a short list of other records become event rows. A turn with no `turn_ended` is `running` only when a run is live in the chat and this is its newest turn, else `interrupted`.

**Derived summary, unedited originals.** The trace is a view the core computes; every step lists the `seq`s of the records it came from (the streamed frames are left out, a step keeps at most 64), and `GET_NATIVE_TURN_RECORDS` serves exactly those records as they stand in the journal, so no field is renamed or dropped on the way (the original-data rule). Frames stay in the event records dialog. A child chat is asked about with its exact `nativeTask` (root session, root run and task), checked against the child's own ownership metadata; unlike the checkpoint handlers it does not verify a worktree, because only the journal is read.

**Bounds.** 500 turns in the picker, 2,000 steps (the rest counted in `stepsOmitted`, still added to the totals), 512 MiB read of one turn (`truncated`), 32 MiB for one line, 64 `seq`s per records request. The records request reads the range line by line and keeps only wanted lines, stopping after the highest `seq`. Nothing is written and no file is added under `~/.ai-bridge`; `serde_json` gained its `raw_value` feature.

**Verification.** Rust: `native::turn_trace` (usage over several frames, retries and first token, an approval wait, tool errors and refused calls, another run's records, text inside a frame making no step, the step and byte caps), `native::store::pages` (`turn_range` and `read_turn_records` equal a complete read on a mapped and an unmapped journal), `handlers::native` (missing parameters, an unknown turn, too many `seq`s, a child with and without its task). Webview: `NativeTurnInspectorDialog.test.tsx` and the ⋮ menu entry. Not measured: the speed of a scan over hundreds of MB.


## Plugins, a simulated provider and provider sign-in — 2026-11-03

### Plugins

`native/plugins/` reads `~/.ai-bridge/plugins/<name>/` and nothing else; the format is in [Plugins](../features/121-plugins/en.md). A plugin bundles what already exists, so nothing new runs in-process: its commands, skills and agents join the user's own lists with `<plugin>-<item>` names and lose a name to the user's own, its hooks join `Hooks::for_turn` and its servers are ordinary disabled entries in `native-mcp.json`.

The digest is taken over the folder's exact relative paths and bytes. Every offer reads the folder and compares, so a change counts at once. `reconcile`, before each turn, turns a changed plugin's record off, removes its servers and returns the notice, which the turn records as one deduplicated `hook_notice`. Changing the bytes back does not bring it back: the record no longer holds a digest. Settings sends back the digest of the row it showed, so a click enables what was on screen.

### Simulated provider

`native/simulate.rs` answers `stream_with` through `enum Answer`, either real HTTP or a script's frames, so the parser, retries, recovery, compaction and journal are the real code; see [A simulated provider](../features/122-simulated_provider/en.md). `ProviderConfig` holds the simulation in memory only and `resolve` short-circuits to it; its `simulate://script` endpoint is refused by profile validation, and no message type names it. Waits go through `retry_wait` and `Simulation::wait`, which only moves a counter. `NativeRuntime::simulate` also skips workspace snapshots and per-record `sync_data`: the soak is about the chat going on, not about a power cut.

The soak test `thousands_of_turns_and_faults_leave_every_journal_valid_and_every_chat_usable` runs 100 chats of 20 turns (2000 turns, 1700 faults, 100 compactions, 200 days waited out) and takes about a minute in a debug build. It uses many chats rather than one because a turn's cost grows with its journal: opening the store reparses it and `validate` replays each compaction, about 0.3 ms per record per turn in debug. A single long chat is `run --simulate --turns <n>`.

### Provider sign-in

`native/provider_oauth.rs` is generic OAuth 2.1 with the user's own issuer details, on the code `native/mcp/oauth.rs` already had (`OAuth::at(path, prefix)` gives it its own file and credential prefix); see [Signing in to a provider](../features/123-provider_sign_in/en.md). `credentialSource: "oauth"` is a third source beside `stored` and `environment`, and the two others do not change. A profile's `oauth` object is shown back, so `validate` refuses a field it does not know, which keeps a client secret out.

`ProfileOAuth::bearer` renews inside a 60-second margin behind one lock, so concurrent requests share one renewal. A transient failure keeps a token that has not really expired, and otherwise reads as `Provider connection failed`, which the turn's recovery waits out without limit. A refused refresh is `SignInNeeded`: `signed_in_token` records one `provider_sign_in_needed`, waits for the sign-in or Stop inside the same request, and records `provider_sign_in_finished`. Side requests (sampling, a title) fail instead of waiting. A 401 renews once, then ends the login. `ai-bridge-agent-tools run` prints the message to stderr and waits until stopped.

### Verification

`native::plugins`, `provider_oauth_tests` over a loopback issuer and gateway (rotation, one renewal, outage, refused refresh then browser sign-in in the same turn, Stop, 401, changed endpoint, device flow, a fake Credential Manager), `simulate_tests` and `headless` tests. No real issuer or gateway was called.

## Stop right after sending — 2026-11-03

User report: a built-in chat could not be stopped after its message was sent. The queue starts a turn by claiming its task (`TaskLimiter`), and `execute_owned` registers the `Run` only after reconcile and the journal open. A Stop in between marked the task stopping, `NativeRuntime::stop` found no run to interrupt, and the turn went on to the end. `TaskLimiter::cancelled(task_id)` is asked right after `runs.insert`, and a set flag interrupts the run at once. Stop marks the task before it looks for the run, and the turn registers the run before it reads the mark, so one of the two sides always sees the other. The turn then ends as `cancelled` before its first provider request.

The webview needed no change for this: Stop and Esc are offered while `runtimeTask` is set, so they reach the core from the moment the message is sent. Not changed: Stop does not end a goal that waits out an outage between turns; Pause does.

### Verification

`native/stop_tests.rs` holds a turn after its slot started it and before its run is registered (`before_run_registered`, test only), sends `STOP_SESSION` through the router there, and asserts a `cancelled` turn, no provider request, an idle runtime and limiter, `STREAM_END` and no workspace snapshot. With the check removed it fails: the turn completes after one provider request.

## Offer a new chat — 2026-11-03

Claude Code asks, when a message is a new task that builds on nothing in the session, whether to do it in a new session (`start_session` with `initiation: "offer"`). The built-in agent now has the same in `offer_new_chat {title}` (`native/new_chat.rs`). The model decides when to ask, so the rule is in the tool's description: the user can replace the system prompt (`native-system-prompt.md`) but not the tool texts. The definition is always in the toolset, so the catalogue and its cache do not move with the conversation, and the runtime refuses, as a `not_started` tool error the model acts on, what the rule forbids:

- a delegated child (it is also left out of the child toolset in `mcp/mod.rs`);
- a turn with an `origin` (a goal's next turn) or a process with nobody to answer cards (`set_unattended`, headless);
- the chat's first request: no `turn_ended` with status `completed` from another run;
- a call after a `tool_call` of this run;
- a call that is not the only one of its reply; the other calls still run.

A call that passes goes through `PreToolUse`, records its `tool_call`, and waits like `ask_user`: a `Pending` on the run, a `permission_requested` whose preview carries the title, the first 2000 characters of the message and the number of attachments, and an entry in `offers` keyed by the request id. That entry holds the message as it was sent (`content`, `attachments` exactly as received, and the chat's stored `nativeModel` choice when it has one), so nothing of it is journaled twice. The wait selects on cancel, the answer and `window_gone`. A working goal with no window gets `unattended_decline` and a tool error at once.

`TOOL_RESPONSE` routes to `Engine::answer_offer` when the request is an offer. `approved: false` is a decline: the result tells the model the user kept the message here, and the turn goes on. `approved: true` acknowledges `{status: "ok", newChat: {content, attachments, nativeModel?}}`, records the result with `choice: new_chat`, runs `PostToolUse`, and `run_loop` returns right after it: no further provider request and no `Stop` hook, so the turn ends `completed`. The generic `answer_inner` refuses an approved answer to an offer, because only the window that receives the payload can start the new chat.

The core does not admit the new chat itself. A send from the core would broadcast its `USER_MESSAGE_BROADCAST` into the window that still shows the old chat, whose handler does not filter by session. The window instead navigates to an empty chat in the same folder and environment (`navigateToNewSession`) and, once that chat is on screen, sends the moved message through the ordinary `sendMessage` with its attachments rebuilt from their payloads (`attachmentFromPayload`) and the old chat's model. So the optimistic row, the queue, the errors and the model chip are those of a typed first message. A window that went to another folder meanwhile sends nothing, and the message is still in the old chat's journal.

Every root request carries the definition, since asking costs one click and changes nothing on its own. The `offerNewChat` setting that could take it out was removed on 2026-11-03, by the user's decision; a stored value is ignored.

### Verification

`native/new_chat_tests.rs` on the loopback gateway: a move hands back the message and its file attachment unchanged, refuses the generic `answer`, ends the turn `completed` after two requests and closes the offer; Continue here leads to a third request that carries the decline; a chat's first message and an offer beside another call are refused while the other call runs; `offerNewChat: false` takes the tool out of the snapshot and a child never has it. Webview: `NewChatOfferCard`, `attachmentFromPayload`, `onAccepted` on an answer, the `offer_new_chat` step line and `moveToNewChat` (sent once the new chat is on screen, never into the old chat or a folder the window left). Not verified: a real model deciding when to ask, and the flow in the running app.

## `claude -p`'s command line and the `aib` command — 2026-11-05

`ai-bridge-agent-tools run` now takes the options of `claude -p`, so a script written for Claude Code changes only the program's name, and a launcher named `aib` runs it. The feature page is [docs/features/100-headless_runs/en.md](../features/100-headless_runs/en.md).

### Options

The helper parses (`src/headless.rs`): `-p`/`--print` (accepted and ignored), `--cwd` (default: the current folder), `-c`/`--continue`, `-r`/`--resume` (and `--session`), `--output-format text|json|stream-json` (`--json` is `stream-json`), `--input-format text|stream-json`, `--permission-mode`/`--mode` with Claude Code's names mapped (`default` is `ask_before_edit`, `acceptEdits` is `ask_before_edit` plus the three file tools allowed, `bypassPermissions` is `bypass`), `--dangerously-skip-permissions`, `--allowed-tools`/`--allowedTools`, `--disallowed-tools`/`--disallowedTools`, `--max-turns`, `--append-system-prompt`, `--model`, `--profile`, `-h`, `-v`, and `--flag=value`. A prompt piped to stdin follows the argument after a blank line. `--input-format stream-json` reads one Claude-shaped user message per line (text blocks only), each a turn of the same chat, and needs `stream-json` output. `--continue` picks the root chat of the folder with the latest `lastTimestamp`; children are not rows of their own.

`--model` and `--profile` are resolved against the saved profiles before anything is written (an unknown profile is exit 2) and set the chat's model the way the picker does (`NativeRuntime::set_model`), on the first turn of the run only.

### What the run returns

`turn_summary` (core) reads the last turn of the journal: `status`, `isError`, `result` (the assistant text after the turn's last `tool_call`), `declined` (`name`, `target` of each `unattended_decline`), `usage` (requests and token counts from the turn's `usage` records) and `error`. The helper adds `type: "result"`, `sessionId` and `durationMs`. `json` prints that object at the end; `stream-json` prints the engine records as before and the object after every turn. The records stay the built-in runtime's own: they are not reshaped into Claude Code's stream events, by the original-data rule and because they are not those events.

### Allowed and disallowed tools

`native/headless.rs` parses a list into `ToolPattern`s: a tool name, Claude Code's name for it (`Bash`, `Read`, `Edit`, `MultiEdit`, `Write`, `Grep`, `Glob`, `LS`, `WebFetch`, `WebSearch`, `Task`, `TodoWrite`), `mcp__<server>` or `mcp__<server>__<tool>`, and for `run_command`/`start_process` (and `Bash`) words in parentheses: `(words:*)` and `(words*)` a prefix, `(words)` the exact command. The words must be plain (`policy::prefix_words`); an allow entry is refused for an open launcher (`rule_prefix_refusal`, the same check as a card's rule). A command is compared through `policy::command_allowed`, which uses the rule matcher's own word splitting, so a command that chains or substitutes never matches a prefix.

The policy is process-wide (`NativeRuntime::set_headless_policy`, a `OnceLock`), so a delegated child follows it too. An allow skips the card only where a prefix rule could (`may_skip_approval`: not Git metadata, not a hard link, not a call that names a secret, not a hook's `ask`); the grant is journaled as `permission_granted` with `scope: "commandLine"` and the entry as `rule`. MCP calls match on the server's and the tool's names. Deny rules from Settings still come first. A disallowed tool named whole is taken out of the toolset snapshot before it is emitted (`HeadlessPolicy::narrow`, which also removes it from Code Mode's routes), so the model never sees it; an entry the chat has no tool for is one `hook_notice`. A disallowed command prefix keeps the tool and refuses a matching command with a `not_started` tool error before any card.

`--max-turns` counts model requests of the root run (`Run.requests`); past it the run records `turn_budget_exhausted` and ends with the existing status `budget_exhausted`, exit 1. `--append-system-prompt` is a system message of its own after the frozen prompt on every root request, beside the one that tells the model which calls run without approval; neither changes the cached prefix. The root `turn_started` records the options as `commandLine` (`allowedTools`, `disallowedTools`, `maxTurns`, `appendSystemPrompt`).

### The `aib` command

`src/bin/aib.rs` in the helper crate finds the helper (`AI_BRIDGE_AGENT_TOOLS`, beside itself, or one folder up) and runs `ai-bridge-agent-tools run` with the same arguments, streams and exit code; on Unix it `exec`s, on Windows it ignores Ctrl+C so the helper stops its turn first. The helper started under the name `aib` (a Unix link) runs `run` directly. `aib` and not `ai-bridge`: that is the retired launcher's command, which some users still have.

`desktop-build` copies `release/aib.exe` to `src-tauri/binaries/aib.exe`, and `tauri.bundle.conf.json` maps it to `bin/aib.exe` as a resource, so the install folder's `bin` holds nothing else and can go on PATH without the uninstaller or the app. Tauri's own NSIS script installs and removes it; there is still no custom script (a test pins both).

`Host::aib_command`, `install_aib_command` and `uninstall_aib_command` default to "this build has none" (`AibCommand::default`, `NO_AIB_COMMAND`); `DesktopHost` implements them in `src-tauri/src/aib_command.rs`, off the async threads. Windows: read `HKCU\Environment\Path` (refusing a value that is not text or not valid UTF-16), append the folder unless an entry already names it (case, quotes, a trailing separator, `/` and `%VARIABLE%`s ignored), write it back with its type kept (`REG_EXPAND_SZ` when there was none), and broadcast `WM_SETTINGCHANGE` with `Environment`. Removing takes out only the entries that name that folder. Elsewhere: the link `~/.local/bin/aib` to the helper next to the app, replaced only when it is a link to a helper of that name, never a foreign file, and `folderMissingFromPath` when `~/.local/bin` is not on the app's PATH. `GET_AIB_COMMAND`, `INSTALL_AIB_COMMAND` and `UNINSTALL_AIB_COMMAND` (`handlers/aib_command.rs`) answer the state or an error; a paired device is refused them (code `command`). Settings › About & diagnostics has the row (`AibCommandRow`).

What the install does not do: change the PATH of programs already running (the app's own terminal panel included), or take the entry out when the app is uninstalled. The feature page says to remove it first.

### Verification

Rust: the parsing, matching, narrowing and summary tests in `native::headless`; `tests/headless_run.rs` in the helper crate starts the real binaries for the json result, `--continue`, allowed tools (the grant, the journaled options and the model's message), `acceptEdits`, disallowed tools, `--max-turns`, `--append-system-prompt`, `--profile`/`--model`, stream-json input, piped stdin, `--help`/`--version` and the `aib` launcher; `handlers::aib_command` through the recording host; `aib_command` in the app crate for the PATH text, and the registry code on a volatile scratch key of the test's own (the real PATH is not touched), the link on Unix, and the pins on `DesktopHost` and the bundle configuration; `wv-test` for `AibCommandRow`. Not verified: an installer built with `bin/aib.exe`, Install on the real PATH followed by a new terminal, the Unix link on a real Linux or macOS install, and any live provider request.

## Regenerating the last reply — 2026-11-05

The user can take the last turn of a built-in chat back and send its message again, as it was (**Regenerate**) or edited (**Edit and resend**), in the same chat. It is not a sibling-version tree and it does not break "one `turn_started` is one run": the new reply is a new turn with a new run id and message id, and no record is edited or reused.

**The record.** One app-owned event, written between turns with its own fresh UUID as the envelope `runId`: `{"type":"turn_withdrawn","messageId":<the send>,"withdrawnRunId":<its run>,"reason":"regenerate"|"edit"}`. It always follows the withdrawn turn's `turn_ended` and precedes the next `turn_started`; because `Store::read_page` cuts only at a `turn_started`, a page that holds the withdrawn turn holds its withdrawal (`pages_keep_a_withdrawal_with_its_turn`). No new file under `~/.ai-bridge`.

**Eligibility** (`native/withdraw.rs` `target`, pure, each refusal an English sentence shown as a toast): the send is the journal's last `turn_started`; its `turn_ended` exists (completed, failed, cancelled or budget exhausted); no `turn_withdrawn` names the run; it has no `origin` (goal, headless); no `delegation_*`, `task_plan_*` or `goal_*` record carries its run, and no `mcp_uncertain` (the provider view leaves a withdrawn run out whole, so its notice that an outside tool may or may not have acted could not reach the model); no `compaction_*` record follows its start; it carries no team template; and no goal is working. `prepare_withdrawal` (read-only) also rebuilds the original attachments from the chat's own stored bytes (`resend_attachments`): an image from `images/<sha>.<ext>` checked against its recorded SHA-256 and size, a text file as the path of its stored `files/<sha>.txt` to read, with the `sourcePath` it was first attached from, which `save_attachments` records again (the model sees the same path as in the first turn; `read_text_file` has no path rule that refuses the copy). `withdraw_turn` takes `reserve_run` (a fork's gate: a running turn, compaction or restore refuses), re-checks that the journal's last `seq` is the one prepared, and writes the record. The send handler additionally refuses while the limiter holds a task of the chat (a queued message), and does not take a send with no text and no attachments for nothing to send when it names a message to withdraw: a message of images only can be regenerated.

**The send.** `SEND_MESSAGE` carries `withdrawMessageId`; no new `MessageType`. On a CLI chat it is refused. On a built-in chat `admit_native` prepares the withdrawal, refuses new attachments or a goal with it, sends the original attachments through the usual checks (image input, image sizes), and writes `turn_withdrawn` just before the work is queued, after the last check that can refuse. If something later fails, the chat has a withdrawn last turn and no new one: nothing is lost and sending the message is an ordinary send.

**The provider view.** `compaction::context::withdrawn_runs` collects the `withdrawnRunId` of every `turn_withdrawn` record over the whole journal, and `view` leaves out every record of those runs (the send, provider messages, tool results, hook context, permission records, notices), as it does for a blocked prompt. The set is taken over all records, not up to a view's end, because a withdrawal is refused when a compaction follows the turn's start: every summary committed before it ends below the withdrawn run and its hashed bytes (`project`, `source`) do not change, and one committed later sees the withdrawal in its own prefix (`a_summary_committed_before_a_withdrawn_turn_still_verifies`). `latest_plan` ignores a withdrawn run's `plan_updated`, the screenshot count ignores its results, and `turns` clears the `closed_groups` of a withdrawn run so no summary ends inside it. `kept_bytes` and `plan_within_turn` may still count its records; they only overestimate. A restore notice written between the two turns keeps its own run id, so the model is still told that files were put back.

**Files.** The webview runs the existing checkpoint restore first (`NativeCheckpointsDialog` in `regenerate` mode, same preview and confirmation, and no question at all when the turn left nothing to restore), and sends only after a restore finished as `completed`. The record and the restore are separate steps: a failure between them leaves the files restored and the turn in place, which the toast says.

**The transcript.** Rows carry `nativeRunId`; `turn_withdrawn` removes the rows of that run (except the rows one id serves across runs: the prompt-context line, the wait line, goal and plan, and the journal, restore and compaction rows) and adds one quiet `native-withdrawn:<run>` line. History replay, live records and `prependNativeHistory` give the same rows. Regenerate is offered by `canRegenerateTurn` from the journal rows the chat holds.

**What it does not do.** No sibling versions, no undo of a withdrawal, no older turns (Fork conversation and Undo this turn remain), no change to external agents, no reverting of commands or MCP effects, no attachment editing. Search, `LOAD_PROMPT_HISTORY`, usage and the title still read the withdrawn turn; an export carries the journal whole.

### Verification

Rust: `native::withdraw::tests` (every refusal, the image and text-file round trips and that a typed send accepts the stored copy and the original `sourcePath` returns), `native::compaction::tests` (the view leaves a withdrawn turn out and keeps the restore notice, the plan, and a summary committed before a withdrawal still verifies), `native::store::pages::tests::pages_keep_a_withdrawal_with_its_turn`, and `native::integration_tests::withdraw_tests` over the loopback gateway (regenerate and edit write `turn_withdrawn` then a new turn, the third request holds the first exchange and not the replaced reply, the attachments return with the same hashes, refusals write nothing (a queued message of the chat included), an images-only message is regenerated, a CLI chat is refused, and a fork after a withdrawal validates). Webview: `nativeProjection.withdrawn.test.ts`, `ChatMessageArea.regenerate.test.tsx` and the regenerate cases of `NativeCheckpointsDialog.test.tsx`. No real service was called.
