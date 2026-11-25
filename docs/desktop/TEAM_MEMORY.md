# Team memory

_Status: design agreed with the user on 2026-11-25. The team server is not built. The local phases that need no server ([Local memory first](#local-memory-first)) are being built from 2026-11-25. This document is the plan the code will follow, and the record of what was decided and why._

AI Bridge already remembers. Each user has memory for every chat, and each project folder has rules and notes that the built-in agent reads and learns. That memory lives on one machine. Team memory is the same idea for a team: what one person's chat learned reaches teammates who work on the same thing. It runs through a small server the team hosts itself.

The motivating case is a product made of several repositories, all in one Bitbucket project, such as `x-java`, `x-map` and `x-map-widget`. One developer makes a change on the Java side, and their chat learns how it is done. Later a teammate works on the same topic in the same repository, and their agent is told what the first chat learned, before it repeats the same mistakes.

## Requirements

| # | Requirement | Source |
|---|---|---|
| R1 | Memory collects on one central server, not inside the product repositories (people work on many branches at once) | User |
| R2 | Memory is divided by team and, when needed, by project | User |
| R3 | The capability can be switched on and off in the app | User |
| R4 | The server address can be changed | User |
| R5 | Another team can install the server on its own machine from one deliverable and use it, with no dependency on the company's Bitbucket | User |
| R6 | Nothing on the server needs root. Ordinary user processes are allowed; firewall, DNS and certificates belong to other people | User's environment |
| R7 | The server is not only a file store: it curates what it receives, finds notes by topic, and shares the work of indexing code | User |
| R8 | A chat may run for days; the server being slow, down or wrong must never stop or damage one | Existing rule of the app |

## What exists today

Team memory extends these pieces instead of replacing them.

- **Local memory.**
  - Global memory is in `~/.ai-bridge/native-memory.json`.
  - Per-folder rules and notes are in `~/.ai-bridge/memory/projects/<folder id>/<key>.md`, one Markdown file per entry with frontmatter. Unknown lines are kept (`desktop/crates/ai-bridge-core/src/native/memory/store.rs`).
  - A folder is known by its Git remote's host and path plus its path inside the repository (`native/memory/folder.rs`).
  - The full behaviour is in [NATIVE_RUNTIME.md › Memory](./NATIVE_RUNTIME.md#memory).
- **What a request carries has ceilings.**
  - The prompt prefix holds rules and the most recently confirmed notes, under `promptBytes`, which is 8 KiB unless set (`native/memory/prefix.rs`).
  - Recall delivers at most three entries and 1.2 KiB at a time (`native/memory/recall.rs`).
  - Recall matches a failed command's error lines, a touched folder, or a key or path the user names. It does no search by meaning.
- **Notes learned without the model.** `native/memory/capture.rs` turns "a command failed, then this worked" into a note.
- **Code navigation.**
  - `find_definitions`, `find_references` and `map_project` work over an in-memory tree-sitter index, a name graph (`native/tools/project_symbols.rs`, `symbol_index.rs`).
  - `search_code` keeps an embedding index per project in `~/.ai-bridge/code-index/<folder id>/` ([NATIVE_RUNTIME.md › Search by meaning](./NATIVE_RUNTIME.md#search-by-meaning-search_code)).
  - A piece of code is known by the first 16 bytes of the SHA-256 of its text, which includes its `File:` and `In:` header lines. Its vector is one byte a number with a scale, and no source text is kept on disk (`native/tools/code_search/store.rs`).
- **Plugins.** Commands, skills, agents, hooks and MCP definitions come as a folder under `~/.ai-bridge/plugins/`, enabled by a signed SHA-256 of its exact contents (`native/plugins/mod.rs`). Sharing those is a separate track, covered under [Later](#later-and-separate).

## Decisions and the alternatives behind them

| Option | Outcome | Why |
|---|---|---|
| Notes inside each product repository (for example `.agents/notes/`), read from the default branch | Rejected | People work on many branches. A note committed on a branch that never merges, or on a release branch, reaches nobody, and team knowledge that belongs to no single repository has no home. |
| A dedicated knowledge repository on the company Bitbucket | Not chosen | It solves the branch problem with no server, but it stores files and does nothing more (R7), and it depends on the company's Bitbucket (R5). It stays a possible backend for a team that wants no server. |
| A WAR for an existing Tomcat | Fallback | It was considered while it seemed root-free work meant Tomcat only. The same `/v1` API would fit a plain-Servlet, H2, Java 11 implementation, if a team can only run Tomcat. |
| A graph database (Neo4j or similar) to make search faster | Rejected | Search is not where the time goes. In one measured 47-minute chat, model time was 1,986 s and tool time 125 s (`ignore/plan.md`, "How the built-in agent spends its time", 2026-11-12). A local name graph already exists. Links between notes and paths are a table. |
| Postgres or pgvector run as a user | Rejected | Each is another long-running process to watch, upgrade and back up without operations staff. SQLite is enough at team scale. |
| Upload raw chat transcripts for the server to mine | Rejected for now | Transcripts hold source code, pasted secrets, customer names and personal remarks. Moving them off the machine is a KVKK and company-policy question, not a design choice. Clients send distilled candidate notes only. |
| **A self-hosted Rust server, run as an ordinary user on Linux** | **Chosen** | It meets R1–R8. It is one binary with no runtime to install, and it builds from this repository with the same toolchain. |

The user said on 2026-11-25 that the rule "memory is never read from a project folder" (`native/memory.rs`, module doc) could be dropped. With a server that rule is not touched: team memory comes from a server the user configured, never from a repository.

## Shape

```
 AI Bridge (each teammate, Windows)                    Team server (Linux, user process)
 ┌──────────────────────────────────────┐   HTTPS     ┌───────────────────────────────┐
 │ local memory (unchanged)             │   /v1       │ entries + envelopes  (SQLite) │
 │ team cache ~/.ai-bridge/team-memory/ │ ◄────────── │ events (audit)       (SQLite) │
 │   entries, note vectors, cursor      │ background  │ proposals, links     (SQLite) │
 │ recall: trigger, paths, topic        │ sync        │ vector cache (flat files)     │
 │ search_code: asks the vector cache   │ ──────────► │                               │
 │   before embedding                   │ propose,    └───────────────────────────────┘
 │ "Share with team" (explicit)         │ upload
 └──────────────────────────────────────┘
          │ chat, embeddings (as today)
          ▼
   company model gateway
```

The server stores, orders and serves. In v1 the work that needs a model happens in the app, where a gateway credential already exists: wording a note and embedding it. Duplicate hints and other curation help come in Phase 2, on the server once the team has a service credential for the gateway, otherwise in the maintainer's app.

## The server

### Deliverable and running it without root

- **What it is.** One statically linked binary, `ai-bridge-team-server` (Linux x86_64, musl), plus a config file the binary writes itself. It is the "one file" of R5.
- **Subcommands.**

  | Subcommand | What it does |
  |---|---|
  | `init <data dir>` | Writes `team-server.toml` with commented defaults, creates the database, and prints the first admin token once. The server keeps only the token's hash. |
  | `serve` | Runs the server. |
  | `token` | Issues, lists or revokes user tokens, and replaces a lost admin token. |
  | `backup <path>` | Writes a consistent copy with SQLite `VACUUM INTO` while the server runs. A plain `cp` of a live database is not safe. |
  | `watchdog` | Calls `/healthz` and starts `serve` again when there is no answer; meant to be run by cron. |
  | `print-cron` | Prints the two crontab lines described below. |

- **Keeping it running without root.**
  - `systemd --user` survives a logout only with lingering, and lingering needs an administrator.
  - The supported path is the user's own crontab:
    - `@reboot <binary> serve --config …` starts it at boot.
    - A line every few minutes runs `<binary> watchdog --config …`. It calls `/healthz` and starts the server again if there is no answer.
  - It will be less reliable than a managed service. The app is designed to expect the server to be away at times ([R8](#failure-behaviour)).
- **Placement.**
  - Data lives in a directory the user owns, by default `~/ai-bridge-team-server/`.
  - It listens on a port above 1024.
  - On RHEL, SELinux may refuse a binary in a home directory or an unusual port. The README that comes with the binary says so.
- **TLS.** Pick one in `team-server.toml`:
  1. Behind an existing reverse proxy that holds the company certificate, listening on `127.0.0.1`.
  2. Direct TLS with rustls from certificate and key files issued by the company CA.
  3. Plain HTTP. This is allowed only when the config says so in so many words, and never on `0.0.0.0` or `::` without it.

  The app shows a plain-HTTP server as **not encrypted** in Settings and never treats it as normal. For a certificate from the company CA, the app's HTTPS client appears to trust the system's certificate store, as it does for Jira and Bitbucket (`atlassian/client.rs`). The user-environment connection path can also merge extra roots (`user_env/http.rs`). Confirm this against the real server before promising it.
- **Health.** `GET /healthz` takes no token and answers only `ok` and the API version: no data, no counts.
- **Upgrades.** A `schema_version` table and forward-only migrations at start. Before migrating, the server writes a `VACUUM INTO` copy beside the database. A binary older than its database refuses to start.
- **What still needs other people.** Opening the port in the firewall, a DNS name, a certificate from the company CA, and, for Phase 2, a gateway service credential. "No root" does not remove these conversations; the README lists them.

### Storage

One SQLite file holds:
- **Entries and their envelopes.**
- **Proposals.**
- **Tokens,** as hashes.
- **Links** from a note to its paths and repository.
- **Vector provenance:** which token uploaded the vector for each hash.
- **Events:** an append-only audit of every propose, approve, reject, retract and token change.

The vector cache is flat files in the app's own packed format, one folder per team and embedding source.

An entry is kept **byte for byte** in the local entry format (Markdown with frontmatter, as `native/memory/store.rs` reads it). The server never rewrites it, which keeps the original-data rule of `CLAUDE.md`. Everything the server adds lives in the envelope beside it:

| Envelope field | Meaning |
|---|---|
| `id`, `revision` | The entry, and which version of it |
| `seq` | Position in the team's feed; the sync cursor |
| `team`, `project` | Where it belongs; `project` is a remote key (below) or null for the whole team |
| `kind` | `note` (the default) or `rule` (maintainers only, few) |
| `state` | `proposed`, `published`, `rejected`, `retracted` |
| `author`, `approvedBy`, `proposedAt`, `publishedAt` | Provenance |
| `vector`, `vectorSource` | The note's embedding and the model and text version it was made with, for topic recall. The proposing app supplies it. When a maintainer rewords a note, the approving app embeds the new text and sends the new vector with the approval. |
| `paths` | Paths inside the project the note is about, for links and recall |

### Teams and projects

- **A team** is a name on the server, such as `java` or `web`. A token belongs to one person and carries a role in one or more teams.
- **A project** is the Git remote's host and path in clear text and lower case, for example `bitbucket.example/x/x-java`. It is the same text `remote_key` in `native/memory/folder.rs` produces, which lower-cases the whole key, and the server compares it the same way. It is never the hashed folder id: that id also covers the path inside the repository, so opening a subfolder would split a team's notes, and a maintainer cannot read it.
- **An entry with no project** applies to every project the team works on.
- **In a chat,** the app gives the team layer the entries of the teams the token can read, either for the whole team or for a project that matches one of the chat's folders. An environment with two repositories, such as Java and Server, gets both, exactly as it already reads both folders' local memory.

### API `/v1`

JSON over HTTPS with `Authorization: Bearer <token>`. It is our own documented protocol, kept in this repository next to the server's code, so the independence principle of `CLAUDE.md` holds.

| Call | Who | Purpose |
|---|---|---|
| `GET /v1/info` | anyone with a token | Server and API version, capabilities, the caller's teams and roles, and the `feedId` (below) |
| `GET /v1/teams/{team}/entries?since=<seq>` | reader | Published entries and retractions after the cursor, oldest first, with the next cursor; a page at a time |
| `POST /v1/teams/{team}/proposals` | contributor | A candidate entry with its envelope fields; returns the proposal |
| `GET /v1/teams/{team}/proposals` | maintainer: all; contributor: own | The queue |
| `POST /v1/proposals/{id}/approve`, `/reject` | maintainer | A decision; approve may carry reworded text, which becomes a new revision, and then carries the new text's vector |
| `POST /v1/proposals/{id}/withdraw` | the author | Takes back an own proposal before it is decided |
| `POST /v1/entries/{id}/retract` | maintainer, or the author for their own | Leaves a tombstone with a new `seq`. An author may retract their own entry even after a maintainer reworded it, since removing cannot steer anyone; the audit records who did it |
| `POST /v1/teams/{team}/tokens` | maintainer | Issues a `reader` or `contributor` token for this team only; maintainer tokens come only from the admin's `token` subcommand |
| `DELETE /v1/tokens/{id}` | maintainer of the token's team, admin | Revokes a token at once. Its open proposals stay in the queue, marked as from a revoked token, and its published entries stay until someone retracts them |
| `POST /v1/teams/{team}/vectors/lookup` | reader | Given an embedding source and piece hashes, returns the vectors it has |
| `PUT /v1/teams/{team}/vectors` | contributor | Uploads vectors the caller embedded for hashes the cache lacked |
| `DELETE /v1/teams/{team}/vectors?uploader=<token id>` | maintainer | Removes every vector one token uploaded |
| `GET /healthz` | nobody | `ok` and the API version |

**The feed.**
- `seq` grows by one with every change in a team.
- Tombstones are never purged, so a client that was away for months still learns of every retraction.
- `feedId` is a random value made by `init`. A database restored from a backup gets a new one, because its `seq` may have gone back. When the app sees a `feedId` it does not know, it drops its cache of that server and syncs from the start.

**Vectors cannot be checked by the server.** A contributor could upload wrong vectors for any hash and skew their teammates' search. So:
- the server records who uploaded each vector;
- the first vector for a hash wins and is never overwritten;
- a maintainer can remove everything one token uploaded;
- the app re-embeds a small random sample of the vectors it receives, at a starting value of 1 in 50. When one does not match, it stops using that team's cache, says so in Settings and reports the uploader to the server.

**Limits,** all starting values, refused with a clear error when exceeded:

| What | Limit |
|---|---|
| An entry's text | 16 KiB |
| A feed page | 200 entries |
| A lookup | 1,000 hashes |
| An upload | 1,000 vectors |
| A proposal body | 64 KiB |
| Requests per token | per minute, set in `team-server.toml` |

Compatibility rules:
- Fields are only ever added, and both sides ignore fields they do not know.
- A breaking change is `/v2`, served beside `/v1`.
- A test pins the `/v1` response shapes.
- An app older than the server, and a server older than the app, must both keep working.

### Roles, tokens and moderation

- **Roles per team:**
  - `reader`;
  - `contributor`, who may propose and upload vectors;
  - `maintainer`, who approves, rejects and retracts, and issues and revokes reader and contributor tokens for the team.

  There is one server admin, who alone makes maintainers.
- **Tokens** come from the admin's `token` subcommand, or from a maintainer through the app for their own team. They are shown once, stored as a hash, sent only in a header and never in a URL. This follows the app's paired-device keys.
- **Publishing.** A proposal waits for a maintainer by default. A team may turn on auto-publish, which comes with a warning: with it on, one chat that read something hostile can steer the whole team.
- **What the curator may do.** It may choose only from fixed actions, so it never writes instructions of its own:
  - keep;
  - merge into an existing entry;
  - drop;
  - reword within a length limit.

  In v1 the curator is the maintainer's app; in Phase 2 it can be a worker on the server.
- **Signals that a note is worth keeping,** strongest first:
  1. The same normalized trigger and command reported by two or more people.
  2. Later confirmations that a note matched and the command then passed.
  3. Similarity to existing entries, which flags duplicates.

  A model's score only breaks ties; it is never the gate.
- **Trust tiers for a proposal:**
  - A note the app learned from a command (`capture.rs`) is narrow, built only from the commands, their error lines and the user's own message.
  - A note the model wrote is free text.
  - Anything saved in a turn that had read outside content (`native/memory.rs`, `tainted`) can be proposed only by hand, behind a card that says so. This needs a taint flag stored on the local entry, which does not exist today.
- **Secrets.** The app scans before it sends, reusing the pattern of the `secrets-in-files` hook (`native/hooks/builtin.rs`). The server scans again, because clients can be old.

## The app

### Settings and credential

- **Settings file.** Global only: `~/.ai-bridge/team-memory.json`, never read from a project, so a repository cannot point the app at a server.
  - `enabled`: absent means off.
  - `url`: with its context path, like the Jira and Bitbucket addresses in `atlassian.json`.
  - `teams`: the ones the user turned off.
- **Unreadable file.** It means off, with a notice, and the file is never rewritten until the user saves. The save first keeps the old bytes as `.bad`, the rule the app's other files follow.
- **Server id.** The first 16 hex digits of the SHA-256 of the normalized address: scheme, host in lower case, port, and the context path without a trailing slash. A token is bound to the server id it was entered for. Changing the address makes a new server id, and the old token is never sent to the new address; the user enters a token again.
- **Token.**
  - On Windows it is in Credential Manager under `ai-bridge/team-memory/<server id>`.
  - Elsewhere it is in the file with mode 0600 (`credential_store.rs`).
  - It is sent only to its own server.
- **Where it appears.** Settings › Memory gains a Team memory box: the switch, the address, the token, the state (connected, not encrypted, unreachable since …), the teams, and for a maintainer the queue.

### Sync and cache

- **What the cache holds.** `~/.ai-bridge/team-memory/<server id>/<team>/` keeps the published entries in the local entry format, their envelopes, their note vectors and `cursor.json`.
- **When it syncs.** In the background, at start and then on an interval. It never syncs per request, so the prompt prefix stays byte-stable for the gateway's cache.
- **Retractions.** A retraction removes the cached entry at the next sync. What a running chat is told depends on the entry:
  - A team rule sits in the prompt prefix, so the chat learns of it through the existing change channel after the history (`prefix::delta`, which works from the prefix's ledger).
  - A team note was delivered by recall into the chat's journal, which `prefix::delta` does not cover. A chat that holds a `memory_recall` of a retracted note therefore gets a short record of its own, journaled and shown to the model after the history, saying that the note was withdrawn and must not be relied on.

### Into the prompt

- **Team rules** are maintainer-made and few. They go into the prefix as one more labelled source, with a fixed share of `promptBytes`, at a starting value of 1 KiB. The share is taken from the notes' quarter, so the user's own rules keep theirs.
- **Team notes** never go into the prefix. They arrive through recall, as one more labelled source inside the existing ceilings of three entries and 1.2 KiB a delivery, and 6 KiB between summaries.
  - Local notes that are due go first.
  - Team notes fill what is left, at most two entries and 800 bytes a delivery, and 3 KiB between summaries.
  - These are starting values. Either way, team notes can never starve local ones.
- **Framing.** They are framed as notes from teammates that may be out of date: data, not instructions. As the prefix already says for memory, they can grant nothing and skip no approval.
- **Recall by topic,** which is new and is the "same topic" of the motivating case:
  - When a user message arrives, the app starts one embedding request for it with the profile's embedding model, beside the turn, with a short timeout (a starting value of 2 s).
  - Recall runs before each model request. Only the first request waits for the vector, and at most until two seconds after the turn began. If it is not there by then, that request goes out with trigger and path recall only, and topic recall joins at the next request of the turn. A failed or late embedding means no topic recall for that message, never an error. This is the local mechanism of [L1](#l1-recall-by-topic-notes-linked-to-files-memory-health-an-index-before-the-first-message), with team notes as one more source.
  - The app compares that vector with the cached note vectors of the same embedding source.
  - It offers the closest notes above a threshold, inside the recall ceiling.
  - Trigger and path matching keep working as today, and apply to team notes too.
  - A note whose vector came from another model is matched by trigger and path only.

### Shared vector cache for `search_code`

- **Asking the cache.** When an index pass is about to embed new pieces, it first asks the team cache for the hashes it lacks: `vectors/lookup` with the embedding source as `index.json` records it. It embeds only what is still missing and uploads those vectors.
- **What stays local.** Search, manifests and line numbers stay local to each working tree. A hit is therefore always right for the branch the user is on, and the branch problem never reaches the server.
- **What the server never has.** No source text and no access to the repositories.
- **Renames miss.** A piece's hash includes its `File:` line, so a renamed file misses the cache once.
- **Privacy.** A vector can partly reveal its text to a determined attacker, and a lookup reveals that some text exists. The cache is therefore per team and needs the team token.

### Share with team

- **The action.** "Share with team" is an explicit action on a local entry, offered in Settings and on the chat's memory row.
- **Before it sends,** it:
  - removes `sessionId`, local paths and the entry's `body` unless the author keeps them;
  - runs the secret scan;
  - shows the exact bytes that will leave the machine.
- **After sending,** the entry becomes a proposal.
- **Undoing.** An author can withdraw their own proposal before it is decided, and retract their own published entry.
- **No automatic sharing.** Local memory is never uploaded on its own, including the notes the app learns itself.

### Failure behaviour

- **No chat waits on the server.** Sync and uploads run in the background. A vector lookup that fails or times out means the pass embeds locally, as it does today, inside a pass that already tolerates being cut off (`native/tools/code_search.rs`).
- **When the server is down, unreachable or answers something unknown,** the app works exactly as it does without team memory, with one line in Settings and nothing in the chat.
- **Uploads** are idempotent and best-effort; one that is lost costs nothing.

### What never happens

- Local or global memory leaving the machine without the author's action.
- Raw transcripts being sent anywhere.
- A team entry granting or skipping an approval, or being delivered as a rule unless a maintainer made it one.
- A request waiting on the network for team memory.
- A project folder configuring team memory.

## Principles of `CLAUDE.md`

- **CLI equivalence.** There is no Claude Code command for this, so it is an app feature with its own documented API. It adds nothing to the CLI adapters. Whether they also get team memory is an open question.
- **Independence.** No SDK and no undocumented protocol: our own `/v1`.
- **Original data.** Entries travel and are stored byte for byte. The envelope is separate.
- **The Host.** Not involved. This is core HTTP, like the Atlassian client. The credential store kind already comes from the host.
- **The data directory.** `team-memory.json` and `team-memory/` become new rows of the `~/.ai-bridge` table in `CLAUDE.md` and `AGENTS.md` when they are built.

## Build, release and toolchain

- **Source.** A new workspace crate, `desktop/crates/ai-bridge-team-server`, on the pinned Rust 1.88.
  - It does not depend on `ai-bridge-core`, which carries tree-sitter, rhai, pdf and zip it does not need. Shared pieces, such as the packed vector format, move into a small crate if both sides need them.
  - `rusqlite` with `bundled` is a new dependency. Its version must build on 1.88.
  - hyper is already in the lock file.
- **Building on the Windows build machine.**
  - `bash ./scripts/build.sh team-server-build` builds the musl binary inside a `rust:1.88` container pinned by digest, through Docker Desktop.
  - It uses its own target directory, never `desktop/target`.
  - It checks that the result is statically linked.
  - It ends with a smoke test in the container: `init`, `serve`, then one round of propose, approve and sync.
- **Testing.** `desktop-test` also compiles and tests the crate on Windows, so its code stays portable.
- **Version.** The server has its own version, apart from `[workspace.package] version`. It changes less often than the app, and the real contract is `/v1`. This is a recorded exception to the app's single version source.
- **Release.** `bash ./scripts/build.sh release-team-server`, separate from `release-desktop`, whose rule of exactly three files stays as it is. It publishes only when the server changes, under its own tag family `team-server-v<ver>`.
  - **Trap:** GitHub makes a newly published release Latest by default. A server release in `Birkankader/ai-bridge-releases` must be published with `--latest=false`, and the script must then check that the app's feed address still answers. Otherwise every installed app loses its updates. A separate repository avoids the trap entirely.
  - The asset names and tag pattern become public contracts once used.
  - `script-test` gets a case for the new command.
- **Source zip.** The source zip covers the crate, which satisfies the AGPL for anyone who receives the binary.

## Local memory first

On 2026-11-25 the user asked what of this vision helps one person with no server at all, and chose to build that first. Each piece below works on one machine, sends nothing anywhere but the profile's own gateway, and is the half of a team phase that does not need the server, so none of it is thrown away later.

### L1: recall by topic, notes linked to files, memory health, an index before the first message

Built on 2026-11-25. Not measured yet: the 0.6 and 0.92 thresholds against the gateway's embedding model, and the two-second wait against its latency.

- **Note vectors.**
  - Each entry of a project's memory gets a vector of its summary, kept in `memory/projects/<folder id>/topics.json`: by lower-case key, the SHA-256 of the text that was embedded, the embedding source and the packed vector of `search_code` (one byte a number with a scale).
  - They are made beside a turn, for the entries of the turn's folders that have none, or whose text or embedding source changed, at most 64 a turn. A turn never waits for them, and a request that fails makes them at the next turn.
  - Only a profile that names an `embeddingModel` makes or reads them. A file that cannot be read is made again.
- **Recall by topic.**
  - At the start of a root turn the app starts one embedding request for the user's message, beside the turn.
  - Only the turn's first request waits for it, and at most until two seconds after the turn began. Later requests use it once it is there. A failed or late vector means no recall by topic for that message, never an error.
  - A note whose vector is at least 0.6 like the message's (a starting value, until Phase 0 measures the gateway's model) is due with the reason `topic`. At most two such notes go in one delivery, inside the existing ceilings of three entries and 1.2 KiB, and 6 KiB between summaries. A note the message names by key still ranks first.
- **Notes linked to files.**
  - An entry can name the files it is about in a `files` frontmatter line, relative to the project folder, at most 12. An older release keeps the line as one it does not know.
  - A note learned from a command that passed after edits names the files that were changed.
  - When a step reads or changes a file a note names (`read_file`, `edit_file`, `write_file`, `apply_patch`), the note is due with the reason `file`. A link is a row of a table, not an edge of a graph database.
- **Memory health, in Settings › Memory.**
  - Each project entry can carry up to three marks:
    - **gone:** every path or file it names is gone;
    - **unused:** never delivered and older than 30 days;
    - **similar:** another entry of the same project has a vector at least 0.92 like it.
  - A filter shows only the entries with a mark. Nothing is archived or removed by the app.
- **An index before the first message.** A new built-in chat in a project getting its composer (`PREWARM_SESSION`) and opening a built-in chat of a project (`LOAD_SESSION`) start the `search_code` index pass for that folder, when the active profile names an embedding model. Before, only a turn's start or a search did. This spends gateway quota with no message sent, which the user accepted.

### L2: curation of what a turn taught

Built on 2026-11-25. Not measured yet: how often the word list finds a correction in real chats, and what the side model makes of the material.

- **When.** At the end of a root turn of a chat with a project, while memory, `capture` and the new `curate` switch are on (on unless turned off), and the turn shows a signal:
  - the user's message reads as a correction or a lasting preference, by a list of words in Turkish and English;
  - or the turn struggled: at least two failed commands before it ended with a passing one.

  Nothing else asks the model. A turn with no signal costs nothing.
- **The request.**
  - It is one side request on the side model, beside the chat and never part of the turn, for at most 60 seconds.
  - It reads:
    - the user's message;
    - the end of the reply before it, when the signal is a correction;
    - the end of the turn's last reply;
    - the commands with their exit codes and first error line;
    - the files that were changed;
    - up to five existing notes of the folder, the closest by vector first.
  - It answers with at most two actions from a fixed set: `add` a note, `replace` an existing note by its key (which is how two notes merge), or `skip`. Free text outside that shape is dropped.
- **Saving.**
  - A curated entry is a note (`lesson`), never a rule, so it is delivered only when it matches and never sits in front of every chat. Rules stay what the user states or approves.
  - A new note whose vector is at least 0.92 like an existing one marks that one as seen again instead.
  - When the turn read nothing from outside the project, a note is saved like a note learned from a command: no card, and the chat shows it with Undo.
  - When the turn read something from outside the project, every action waits in Settings (`memory/pending/`) until the user approves it.
  - Source `harness`; the body says which chat and turn it came from.

### L3: past chats and words

Built on 2026-11-25, with two differences from the text below. The words of `search_chats` are BM25 over each turn's text, read from the journals at every search, because the existing scan matches substrings and does not rank; and `chat-index/` keeps only vectors and the hashes of the texts they were made from, no byte offsets, so every search reads the journals again within the bounds (300 chats, 16 MiB each, 128 MiB, five seconds). The tool is offered to console runs too. Not measured yet: the 0.35 likeness floor of `search_chats` and the weight of the word ranking in `search_code`.

- **`search_chats`.**
  - A read-only tool of the built-in agent for root chats.
  - It searches the built-in agent's earlier chats of the same project folder: "how did we fix this last month". The current chat and child chats are left out.
  - Two rankings are fused:
    - **words**, the existing bounded scan of the journals;
    - **meaning**, one vector per turn (the user's message and the turn's last reply), when the profile names an embedding model.
  - A hit names the chat, its title, its date, why it matched, and an excerpt of the matched turn, at most 800 characters, read from the journal.
  - The turn vectors are in `~/.ai-bridge/chat-index/`: vectors, hashes and byte offsets into the journals, never text. A journal is read again only from where it was last read, and a journal of more than 16 MiB is read from its last 16 MiB.
  - Its result counts as outside content for memory, because an old chat may hold what a web page said. A memory save later in that turn shows its card.
- **Words for `search_code`.**
  - Each piece of a file also gets its terms as 32-bit hashes with counts, kept in `code-index/<folder id>/terms.bin` beside its vector. The terms are kept as hashes, not text.
  - `search_code` fuses three rankings: meaning, the names of definitions and paths, and BM25 over those terms.
  - An index made before this gets its terms at its next pass, which reads and cuts the files again without embedding them again.

### Decided by the user for these phases (2026-11-25)

- A curated note of a turn that read nothing from outside is saved without a card, as project memory is today.
- Indexing when a chat opens may spend gateway quota before a message is sent.
- Past chats are searched by a tool the agent calls, not only in the UI.
- L1, L2 and L3 are built in this order, with a commit after each.

## Phases

The effort figures are rough estimates, not commitments. The local phases L1–L3 ([Local memory first](#local-memory-first)) come before the team phases and need none of them.

| Phase | Scope | Done when | Effort |
|---|---|---|---|
| **0: measure** | Run `ignore/embed-eval/embed_eval.py` against the gateway on real chats of a project. Record cold-index time and embedding requests per person. | We know where the first right file ranks with embeddings against BM25, and what a cold index costs. If embeddings do not find the right file, the topic part of 1a and all of 1b are reconsidered before they are built. | Days |
| **1a: team notes** | **Server:** `init`, `serve`, `token`, `backup`, `watchdog`; entries, proposals, approve, reject, retract, feed. **App:** settings, token, cache, team layer in recall (trigger, path, topic), Share with team, a maintainer's queue in Settings. | A teammate's chat is offered a note another teammate shared, approved and synced, by topic. Proposed, approved and rejected counts are visible. | 3–4 weeks |
| **1b: vector cache** | `vectors/lookup` and upload; `search_code` asks before it embeds. | A teammate's first index of a shared repository hits the cache for over 80% of its pieces, and the first search waits less. | 1–2 weeks |
| **2: curation** | Duplicate hints, corroboration counts, confirmations ("matched, then passed"), rewording as a proposal. All of it runs on the server once a gateway service credential exists, otherwise in the maintainer's app. Also an audit view, several teams, and project scoping in the UI. | Maintainer minutes per note go down. Recall deliveries followed by a passing command go up. | 3–4 weeks |
| **3: only if the numbers justify it** | A server-side index of a base branch, for repositories a person has not cloned. Edges between repositories, such as a Java client call to a Server endpoint. OIDC sign-in. | Time to the first relevant file in a repository the person has not cloned; edge precision measured by hand. | Months |

### Later and separate

The user's first question also asked to share skills, agents and team templates. That track is separate. Those would travel as plugin bundles through the existing digest gate (`native/plugins/mod.rs`), from this server or from a Git catalogue repository. Plugins cannot carry team templates today, and installing works only from a local folder.

## Not building

- A graph database, Postgres, or any second long-running process beside the server.
- Raw transcript upload.
- Auto-publish on by default, or a model that publishes without a person.
- Source code stored on the server, or a server that clones repositories (until Phase 3, and only if measured).
- A language server on the server.
- A model request that waits on a network call for team memory. The one embedding call topic recall makes runs beside the turn and is skipped when it is late.
- A Windows build of the server, or ARM, in v1.

## Open questions

- **Maintainers.** Who maintains each team's notes, and how many minutes a week can they give it? Is waiting for approval acceptable, or does a team want auto-publish?
- **Network.** Who opens the port, gives the DNS name and issues the certificate? Is plain HTTP inside the network tolerated meanwhile?
- **The host.** Are user crontabs allowed on the intended host, and does it reboot unattended? Which distribution does it run, and in which SELinux mode?
- **No root.** Is "no root" confirmed as a missing permission only, and not a policy against running one's own services?
- **Team rules.** How many team rules may a team have? The prefix share is 1 KiB to start.
- **Retention.** How long are rejected proposals and audit events kept?
- **Gateway.** Who grants a service credential for the server, and are embedding and chat quotas metered per key?
- **Legal and security.** Does the legal or security unit have a position on chat-derived notes, even distilled ones, leaving people's machines?
- **Authorship.** Is the author's name visible to teammates?
- **Leaving.** What happens to someone's entries when they leave the team?
- **Vector cache scope.** Is the cache per team, or shared by everyone on the same embedding model?
- **CLI adapters.** Do Claude Code and the other CLI adapters also get team notes, or only the built-in agent?
- **Publishing.** Is the server binary published in `ai-bridge-releases` with `--latest=false`, or in a repository of its own?
- **Phase 0 as a gate.** Does its result decide whether the topic and vector parts are built?

## Decision log

- **2026-11-25.** The user asked whether teams could share memory, skills, agents and teams. The discussion was held with Fable as consultant, and the claims about current behaviour were checked in the code. In order:
  1. Notes inside product repositories, rejected because people work on many branches.
  2. A dedicated Bitbucket knowledge repository, not smart enough and tied to the company's Bitbucket.
  3. A Tomcat WAR, considered because of the no-root constraint and kept as a fallback.
  4. Once it was clear that only root is missing, a user-level Rust server on Linux.
  5. A graph database, rejected on the measured split between model time and tool time.

  The user accepted this scope: curated team notes with approval, recall by topic, a shared vector cache and note-to-path links, with no graph database. Nothing was built.
- **2026-11-25, later.** The user asked what helps one client with no sharing. With Fable's review of the code, the local phases L1–L3 were drawn up ([Local memory first](#local-memory-first)). A graph database was rejected again, for one machine too. The user answered the three open questions of those phases and asked for them to be built in order, with a commit after each.
