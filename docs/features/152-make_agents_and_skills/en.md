# Make subagents and skills in the app

Until now a [subagent](../093-agents_as_files/en.md) was a Markdown file you wrote by hand in
`~/.ai-bridge/agents/`, and a [skill](../069-custom_commands_and_skills/en.md) a folder you made by hand in
`~/.ai-bridge/skills/`. Settings could only switch them on and off. Now both are made, edited, renamed,
imported and deleted in the app, next to your [teams](../133-team_templates/en.md), and every subagent and
team has a colour and an icon, so you can tell them apart in the **Subtasks** panel while several tasks run.

Nothing here grants anything. A subagent's tool list only narrows what its tasks have, a skill's text and its
`allowed-tools` approve nothing, and every approval, the sandbox and your hooks apply as always. The editors
write only your own folders in `~/.ai-bridge`; a project is never read or written.

## Subagents, skills and teams in one place

They are one area with three tabs: **Subagents**, **Skills** and **Teams**. Open it with **Subagents & skills**
in the session rail, from the command palette (Ctrl+K: "Subagents", "New subagent", "Skills", "New skill",
"Teams"), or with **Open Subagents**, **Open Skills** and **Open Teams** in Settings › Commands & skills, where
the lists used to be. It needs no project, and a window left on any tab or editor comes back on it at the next
start.

## A face for every subagent and team

- **Color**: one of eight, the same names Claude Code uses for agents: red, orange, yellow, green, cyan,
  blue, purple and pink. Each is drawn with colours checked in the light and dark themes.
- **Icon**: one of 24 (map, globe, database, chart, beaker, bug, shield, code, terminal, document, book, cube,
  server, cloud, eye, pencil, puzzle piece, rocket, light bulb, graduation cap, camera, wrench, sparkles,
  people).
- **Default**: with none chosen, a subagent gets a colour and an icon from its name, and a team from its id, so
  renaming a team does not change its look. The general subagent (a task with no named subagent) has its own
  plain mark.
- The seven [GIS subagents that come with the app](../126-gis_agents/en.md) have their own: the CRS reviewer a
  red shield, data engineering an orange server, PostGIS a blue database, spatial analysis a purple chart, web
  mapping a cyan globe, remote sensing a green camera and QGIS plugins a yellow puzzle piece.

Choose them under **Appearance** in the subagent or team editor. The mark appears beside the name on subagent
and team cards, in the team picker, on the plan card's steps and the team editor's steps, on the cards of the
**Subtasks** panel and on a child chat's row in the session rail. It is decoration: the name is always there too.

A subagent keeps them as `color` and `icon` in its file's frontmatter, so the same file works in Claude Code,
which reads `color` and ignores `icon`. A team keeps them in `native-team-templates.json`, and the copy of the
team a message carries keeps them too. A colour or icon the app does not know is ignored and the default is
drawn; it never switches a subagent off.

## The Subagents tab

A card for every subagent: its mark, name and description, where it comes from (**Yours**, **From the plugin …**,
**Comes with the app**), whether it is read only, how many tools it may use or **All tools**, the teams that
use it, and its on/off switch. A file that does not load is a card with the reason and **Fix**. A line at the
top says how much of the subagents' description budget is used: every enabled subagent's name and description
go with every request, at most 8 KiB, and a subagent past it is marked **Not offered now**.

**New subagent** opens an empty editor, and **Import subagent file…** copies a Markdown file you pick into your
folder after the same checks as a save; it refuses a name you already have.

### The subagent editor

- **Name**: the file name, letters, digits, `-` and `_`, up to 64. The editor says which characters are not
  allowed as you type, refuses a name you already use, and says when your subagent would replace one that comes
  with the app or a plugin.
- **When to use it**: the description the model reads on every request to choose a subagent, one line, up to
  1024 characters.
- **Instructions**: what the subagent is told when it takes a task, Markdown, up to 32 KiB.
- **Tools**: **Every tool the task has**, or **Only these** with the built-in tools as checkboxes in groups
  (read, search, edit files, commands, Git, web, MCP, delegation, memory, chat). The list comes from the app,
  so the names are the ones the runtime uses. A name in the file the app does not know is kept and shown as an
  unknown tool, and you can add an MCP tool by name (`mcp__<server>__<tool>`).
- **Read only**: its tasks run in plan mode and change nothing.
- **Appearance**: colour and icon.
- **File**: the text as it is saved, with **Open file** and **Show in folder**. **Edit as text** edits the
  file's exact bytes instead of the form, and a file that does not load opens here with its problem so you
  can fix it.

**Save** writes the file at once (a temporary file, then a rename), and every window and a paired device
update. A save changes only the keys the editor owns (`description`, `tools`, `read_only`, `model`, `color`,
`icon`) and the instructions: every other frontmatter line, such as Claude Code's `name`, stays where it was,
and so do the file's line endings. The **Model** field is described in
[A model per subagent](../160-a_model_per_agent/en.md). A save whose text would not load is refused with the reason under its field, and
a file that changed on disk since you opened it is not overwritten: the editor says so and offers **Reload**.
Unsaved changes are kept if you leave the tab, and leaving the editor asks first.

**Rename** names the teams that use the subagent before it saves, then changes those teams to the new name; if
a step fails, nothing is left half renamed. **Delete** (only your own) names the teams that use it, which then
show it as off.

A subagent that comes with the app opens read only with **Customize**, which saves your copy under the same
name; your copy replaces the app's, and **Restore the app's version** deletes your copy. A plugin's
subagent opens read only with **Duplicate as your own**, under a free name.

## The Skills tab

A card for every skill: `/name`, its description, where it comes from, whether only you or only the agent
can start it, its argument hint, its suggested tools, how many files it has, and its on/off switch. A line
says how much of the 8 KiB skills list in every chat's prompt is used. **New skill** and **Import skill
folder…** (for example a Claude Code skill: only `SKILL.md`, `references/` and `scripts/` are copied, within
the limits, and links are refused).

### The skill editor

- **Name**: the folder name, which the editor keeps equal to `name` in `SKILL.md`.
- **Description**: what the agent reads to decide when to open the skill, up to 1024 characters.
- **Instructions**: the body of `SKILL.md`, up to 48 KiB. The hint says where what you type after `/name`
  goes.
- **Who can start it**: **The agent can use it by itself** (`disable-model-invocation`) and **Show it as a /
  command** (`user-invocable`). Turning both off is refused, as the loader would refuse it. **Argument hint**:
  up to 200 characters.
- **Allowed tools**: a list kept in the file for Claude Code (at most 32), with the note that it approves
  nothing in AI Bridge and that the copy Claude Code gets leaves it out.
- **Its own files**: the skill's `references/` and `scripts/`, once the skill is saved: **New file**, open
  and edit a text file in place (up to 128 KiB), **Rename or move**, delete, and **Add files from disk…**,
  which names any file it left out and why (a name not allowed, too large, a link, already there, the 64-file
  limit). A file that is not text or is too large is listed and can be deleted, not opened. The limits are
  shown: 64 files, 4 folders deep. The app never runs `scripts/`; the agent can only read them, and Claude
  Code gets them through the app's plugin and runs one only after its own approval.
- **Preview**: the line the agent's list of skills has in every chat (or that it is not offered), what
  `read_skill` gives it, and what `/name` sends.
- **Try it**: opens a new built-in chat in the window's project with `/name ` in the message box and the
  cursor after it, nothing sent. It is off, with the reason, until the skill is saved and on, while it has
  unsaved changes or no `/` command, without an open project, and when new chats do not start on the built-in
  agent.

Save, **Edit as text**, the "changed outside the app" refusal (for `SKILL.md` and for each file), Customize and
Restore for the app's skills and Duplicate as your own for a plugin's work as for subagents. **Rename** asks
first, because the folder and the `/` command both change, and is refused when the new name exists.
**Delete** removes the whole folder after a confirm that lists its files. **Duplicate** copies the text
files too and names any it could not copy.

## Draft with the model

On a new subagent or a new skill, **Draft with the model** takes one or two sentences of what you want and fills
the name, the description and the instructions (for a subagent also suggested tools and read only, for a skill
an argument hint). It is one request to the side model of your active built-in profile, or its own model when
there is no side model, like a chat title or a commit message. Nothing is saved: the fields fill, and you read,
change and save them. A field you already wrote in is not overwritten without asking (**Replace** or **Keep
mine**; empty fields fill either way), the suggested name is changed to a free one when yours is taken, and an
answer that comes after **Cancel** is dropped. The suggested tools are only names the app knows. Without a
configured profile the draft says so.

## The built-in agent looks things up and delegates without being told

The built-in agent's [default system prompt](../079-system_prompt/en.md) changed with this release:

- When an answer depends on something outside the workspace that it does not know or that may have changed (a
  library's API or newest version, an error message, documentation, a standard, a date), it searches the web or
  reads the official page itself before answering, and cites what it found, instead of saying it does not know
  or asking you to search. It still searches the workspace first when the workspace can answer.
- It decides to delegate by itself: wide research over many files or sources goes to read-only subtasks,
  independent parts of a job to subtasks in parallel, and dependent steps to a plan of tasks. A subagent of
  yours whose description fits is used for its task.
- In bypass permissions, looking things up and delegating need no permission, like the rest of the work. In
  the other modes their approval cards are unchanged.

If you edited the system prompt in Settings, your text is still used; **Restore default** brings in the new
one.

## Not covered

- The model never writes a subagent, a skill or a team itself: only the editors do, on your click.
- Subagents and skills cannot be read from a project or shared, and other agents (Claude Code and the external
  agents) do not get an editor; Claude Code still receives your enabled skills through
  `~/.ai-bridge/claude-plugin/`.
- No uploaded images or free colours: the eight colours and 24 icons are the choice.
