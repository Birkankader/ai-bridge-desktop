# Skill options and bundled files

A skill's `SKILL.md` can carry four of Claude Code's own frontmatter keys, and a skill folder can
bring its own `references/` and `scripts/` files. The skill still adds no authority anywhere: nothing
in it approves a tool, on the built-in agent or on Claude Code.

```markdown
---
name: release
description: Tag and publish a release of this app
disable-model-invocation: true
argument-hint: <version> [notes]
allowed-tools: Read, Bash(git tag:*)
---

Run the full test suite, tag the release, then publish it.
```

## The four keys

| Key | Built-in agent | `/` panel (every agent) | Claude Code | Skills tab (**Subagents & skills** in the sidebar) |
|---|---|---|---|---|
| `disable-model-invocation: true` | The skill is not listed in the prompt, so the agent is not offered it. Once you start it with `/name`, the agent may read it and its files: when the skill has files of its own, the `/name` command tells the agent the skill's name, which `read_skill` needs. | Unchanged: it is the way to start it | The key is written into Claude Code's copy | "Starts only with /name" |
| `user-invocable: false` | Listed as usual | No `/` command | The key is written into the copy | "Only the agent uses it; no / command" |
| `argument-hint: <text>` | | Shown muted after `/name` | The key is written into the copy | "Arguments: ..." |
| `allowed-tools: ...` | Shown only (see below) | | Not written | "Suggests tools: ... (never approved in advance)" |

- `true` and `false` are the only values the two switches take (any case). Any other value, an
  `argument-hint` over 200 characters, or an `allowed-tools` list over 32 entries or with an entry over
  128 characters, makes the skill a **frontmatter** problem: it is listed on the Skills tab with the
  reason and never loaded. A typo must never quietly expose a skill you meant to hide. A skill you wrote
  before this release with, for example, `disable-model-invocation: yes` shows that problem until you
  write `true`. A trailing comment on the same line (`true # only /name`) counts as part of the value, so
  keep comments on their own line.
- `disable-model-invocation: true` together with `user-invocable: false` leaves nobody able to start the
  skill. It is listed with its description and the reason (**invocation**), never loaded, and the agent
  cannot read it either.
- `allowed-tools` is a list in Claude Code's words: inline (`Read, Grep`, `Read Grep`,
  `[Read, "Bash(git:*)"]`) or a block of `- Read` lines. It is split on commas, else on spaces, outside
  parentheses, and kept as written.

## `allowed-tools` never approves anything

In Claude Code that key pre-approves tools. Here it does not, on any agent: the Skills tab shows it,
and the built-in agent gives it to the model as a suggestion (`read_skill` answers with `allowedTools` and
the note "Suggested by the skill; never approved in advance"), and the copy of the skill that Claude
Code reads does not carry it. A skill must not have more authority on one agent than on another, and
the approval cards, the sandbox and your command rules are the only things that decide what runs.

## Bundled files

Regular files under the skill's `references/` and `scripts/` folders are part of the skill:

```
~/.ai-bridge/skills/release/SKILL.md
~/.ai-bridge/skills/release/references/versioning.md
~/.ai-bridge/skills/release/scripts/changelog.sh
```

- At most 64 files per skill, at most 4 folders deep below `references/` or `scripts/`, and every
  name made of letters, digits, `.`, `_` and `-` and not starting with a dot. Other files and folders
  (`assets/`, a note next to `SKILL.md`) are ignored.
- A link or a junction, a file or a folder, is skipped and never followed.
- `read_skill {name}` now also answers with `files` (`path` and `bytes`, sorted), `filesTruncated` when
  there were more than 64, and `linksSkipped` when links were left out.
- `read_skill {name, file}` reads one of them. `file` must be, character for character, a path from a
  fresh listing; `../x`, an absolute path, `SKILL.md` or a path not listed all answer "That skill has no
  such file". A file is read as text up to **128 KiB**, with a `truncated` flag beyond that; a file that
  is not text answers "That file is not text". A skill you turned off answers like a name that does not
  exist.
- **Scripts are only read, never run.** The agent runs one with `run_command` and its usual approval;
  no folder path is handed out for it.
- The app's own skills have no bundled files. A card on the Skills tab shows the count of files.

## Plugin skills

A plugin's `skills/<folder>/SKILL.md` takes the same four keys, and its `references/` and `scripts/`
files are read from the verified bytes the plugin was enabled with, never from the disk again: a
plugin changed after you enabled it is off, and its old files are not served. A plugin skill with a bad
option, or with both switches off, breaks that plugin with the reason, as any other broken part does.

## Claude Code

Claude Code reads your skills from `~/.ai-bridge/claude-plugin/`, which the app writes. Each copy keeps
the name, description and instructions, adds `disable-model-invocation`, `user-invocable` and
`argument-hint` when you set them, never `allowed-tools`, and carries the skill's `references/` and
`scripts/` files so Claude Code can read them next to the skill. A file over 128 KiB is left out of the
copy rather than cut. The copy is rewritten only when a byte differs, and a file you removed from the
skill disappears from it at the next chat start.

## What is left out

- Any effect of `allowed-tools` on approvals, the sandbox or the tools offered.
- Running scripts, binary `assets/`, and Claude Code's other keys (`hooks`, `model`, `context`,
  `agent`, ...): still ignored and not copied.
- OpenCode and DeepSeek keep the `/` command only, as before.
- `argument-hint` for your own `commands/*.md`.
- Browsing a skill's file tree in the list; only the count is shown. Since 0.30.0 the Skills tab's editor
  shows the tree and edits the four keys and the files: see
  [Make subagents and skills in the app](../152-make_agents_and_skills/en.md).

The `read_skill` tool's description grew by a sentence, so a chat's cached prompt prefix is rebuilt
once after the update.
