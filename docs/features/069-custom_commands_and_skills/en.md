# Your own commands and skills in the built-in agent

The built-in AI Bridge agent can now use instructions you write yourself: Markdown **commands** that
appear in the `/` panel and **skills** the agent reads when a task needs them. Both live in your own
data folder, are global only, and grant nothing: a command is a message you would have typed, and a
skill is a page of instructions.

## Commands

Put a Markdown file in `~/.ai-bridge/commands/` — on Windows, open Settings › Commands &
skills › **Your commands** and press **Open folder**. The file name is the command's name, so
`review.md` is `/review`.

```markdown
---
description: Review the staged diff
---

Review the staged Git diff. Pay attention to $ARGUMENTS.
```

The optional `---` block only supplies the description shown in the panel (without it, the first
non-empty line of the body is used). When the command runs, **`$ARGUMENTS` is replaced** with
whatever you typed after the name: `/review the tests` sends the text with `the tests` in place of
the placeholder. The message is sent as **your** message — the transcript shows the expanded text,
not `/review`, and the model treats it as your words.

Your commands and the skills are under **Commands & skills**, the first section of the panel in a
built-in chat. Cursor puts its menus above the commands; here the commands come first, because a `/` is
typed to look for a command.

The panel re-reads the folder **every time it opens**, with no `/reload`. Picking a command sends its
text at once. One with `$ARGUMENTS` first puts its name into the message box, so you can type the rest
and send it.

A file that cannot run still appears in the panel, disabled, with its reason:

- the name uses something other than letters, digits, `-` and `_`;
- it is a link (symbolic link or reparse point), which is never followed;
- it is not valid UTF-8, or could not be read;
- it is larger than **32 KiB**;
- it has no text;
- its `---` block is never closed.

Nothing is read from a project: a repository cannot add, change or shadow a command, so text you did
not put in your own folder can never run under your name.

## Skills

Since 0.30.0 a skill can be made, edited, imported and tried on the **Skills** tab of **Subagents & skills**
(a row of the session rail), which writes the folder for you; see
[Make subagents and skills in the app](../152-make_agents_and_skills/en.md). A skill is a folder with one
`SKILL.md`:

```
~/.ai-bridge/skills/release/SKILL.md
```

```markdown
---
name: release
description: Tag and publish a release of this app
---

Run the full test suite, tag the release, then publish it.
```

The folder name is the skill's identity and must match `name` in the frontmatter; `description` is
required and may not exceed 1024 characters. A skill is listed in every native chat's prompt by name
and description, and the agent reads the one it needs with a read-only **`read_skill`** tool. That
tool takes a **name**, and for one of the skill's own `references/` or `scripts/` files a path that
must equal one the tool itself listed, so it cannot be pointed anywhere else; it refuses linked
folders and files and reads at most 48 KiB of `SKILL.md` and 128 KiB of a bundled file. The skill's
frontmatter can also keep it out of the prompt or the `/` panel and show an argument hint, see
[Skill options and bundled files](../148-skill_frontmatter_and_files/en.md).

The **Skills** tab turns each skill on or off (Settings › Commands & skills › **Skills** now only opens
it). The choice is global and
kept in `~/.ai-bridge/native-skills.json`; if that file cannot be read, no skill is enabled and the
page says so rather than guessing.

The transcript says next to the project rules how many skills the agent was offered. Only their
names and descriptions reach the model; a skill's text is read only when a task needs it, and that
read shows as a `read_skill` call, so a greeting reads no skill.

## What a skill and a command cannot do

- No approval, grant or rule comes from a skill or a command. A skill is instructions; the approval
  rules still decide every edit, command and MCP call.
- A skill's `allowed-tools` is shown and never approves a tool, on any agent.
- A skill cannot be read from a project, and a project cannot turn one on or off.
- A command does not become a shell command: it is message text, so it has no side effect beyond the
  tools the agent then asks to use.
- Nothing here runs a hook. Hooks are a feature of their own, and you enable each set yourself:
  see [Your own hooks for the built-in agent](../072-hooks/en.md).

## Limits

- Up to 100 command files and 64 skills are considered.
- The skills block of the prompt is capped at 8 KiB; a skill that does not fit is left out and named
  in the transcript.
- The command folder is read when the panel opens, not watched.
- A command body is sent as written; only `$ARGUMENTS` is substituted.
