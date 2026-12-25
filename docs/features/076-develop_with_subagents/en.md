# Develop, test and validate in separate subagents, shown as child chats

Ask an agent to build something and it used to do all of it in one conversation: it wrote the code, tested its own code and judged its own result. The app now ships a skill, **develop-with-subagents**, that splits the work. One subagent develops, another tests, a third validates, and the main chat coordinates them. They run on the agent you are already using, and they appear under your chat in the left sidebar.

## Starting it

- **On the built-in agent and on Claude Code** the agent can pick the skill up by itself when you ask for a real change. A question or a change of a few lines stays in the main chat.
- **On every agent** you can start it by hand: type `/develop-with-subagents` in the input, then what you want built. The skill's instructions go out with your request.

It is listed on the **Skills** tab (**Subagents & skills** in the left sidebar) with the note that it comes with the app. Turning it off there removes it everywhere, including the command. A folder of your own named `develop-with-subagents` in `~/.ai-bridge/skills/` replaces it.

## Your own skills, on every agent

Put a skill in `~/.ai-bridge/skills/<name>/SKILL.md`, with `name` and `description` at the top, and it works across the app. **New skill** on the same tab writes one for you ([Make subagents and skills in the app](../152-make_agents_and_skills/en.md)).

- On every agent it is a `/<name>` command.
- The built-in agent and Claude Code also use it by themselves when it fits. On Claude Code a chat already running sees a new skill the next time its process starts.
- OpenCode and DeepSeek Harness have the command only.

What is read is `SKILL.md` and the files in the skill's own `references/` and `scripts/` folders ([Skill options and bundled files](../148-skill_frontmatter_and_files/en.md)). On Claude Code settings such as `allowed-tools` or `hooks` are left out, because a skill guides the work and never adds authority. The folder is global on purpose: a project is never read, so a repository you cloned cannot add a skill you would trust.

The skill guides the work and grants nothing: every subagent asks for the same approvals as the main chat.

## What it does on each agent

| Agent | The subagents | What it means |
|------|------|------|
| **AI Bridge** (built-in) | `delegate_task` | Each one works in its own copy of the project. Its changes reach your project only when you approve them |
| **Claude Code** | The CLI's own `Agent` tool | They work in the same folder as the main chat |
| **OpenCode** | Its own `task` tool | They work in the same folder as the main chat |
| **DeepSeek Harness** | Its own subagent tool, if it has one | Without one, the agent says so and does the three steps itself, one after another |

## Child chats in the sidebar

A chat that started others has an arrow in front of its title, and its children sit under it, indented. They open by themselves under the chat you are in, and under a chat that is at work. Otherwise the arrow opens and closes them.

A child shows a dot while it runs, the same words as any chat when it runs or waits for you, and a word when it failed, was cancelled, was interrupted, ran out of budget or ended with an unknown outcome. Children have no rename or delete of their own: they are part of their parent's work and go with it.

What a click opens depends on the agent:

- **AI Bridge:** the child's own chat, live. The parent directs it, so a bar stands in place of the input with **Back to the lead agent** and, while it runs, **Stop this task** and a small box to write to it ([Messages to a running task](../143-messages_to_a_running_task/en.md)). What it asks for appears on the usual card, and you can answer it right there.
- **Claude Code:** the subagent's transcript, read-only.
- **OpenCode and other agents:** what the subagent was asked and what it answered. Those agents keep nothing more for this app to read.

## Bringing a child's changes into your project

On the built-in agent a child's edits stay in its own folder. When it finishes, the main chat asks to bring them in, with a card showing every file and its diff. Only after that does the next child start, so the tester sees the developer's code. If a file changed in your project in the meantime, the card does not come up and the agent is told which file conflicts. In plan mode this is refused, and **Auto-approve all file edits in this chat** covers it.

## Approvals and limits for longer work

- A child's card now has **Allow for this task**. For edits it covers the rest of that child's edits; for a command, that exact command. It lasts for that child only and never reaches the main chat or another child.
- **No time limit.** A child runs as long as its work takes, and so does the group: a three-hour task is fine. The old limits also counted the time a child spent waiting for your approval. You can stop a child at any moment.
- A child has no limit on its requests and tool calls unless the main chat sets one.
- One turn of the main chat can start up to 1,024 children, up from 4, with no shared limit between them. At most 3 run at once by default; **Subagents at once** in Settings › Agents & models › AI Bridge › Advanced sets 1 to 8.

## When a child stops before it finished

A child that runs out of a limit it was given, or whose run breaks, keeps what it did. The main chat reads its report and starts another child that goes on from there, with those changes already in its folder, instead of starting over. Applying the last child's result brings in the whole chain, on one card. If a file changed in your project in the meantime, the agent is told which one before a new child starts.

A child you stopped stays stopped. The decision to go on is the main chat's, from what the report says; there is no automatic restart behind it.

Every child keeps its own folder until you remove it in Settings › Computer & remote access › **Retained task files**, so long chains take disk space.

## Limits

- On Claude Code the skill reaches the CLI through its `--plugin-dir` flag, from a folder the app writes at `~/.ai-bridge/claude-plugin/`. Nothing is written to `~/.claude`.
- OpenCode and DeepSeek Harness do not pick the skill up by themselves. Use the command.
- Children are shown for the chats of the window's current environment, not under chats listed from other environments, and not while the sidebar search is filtering them out.
- On OpenCode and DeepSeek Harness a chat's arrow appears once the chat is open, because telling that it has children means reading its whole history.
- In an environment with several folders, a built-in child works in a copy of one folder: the first unless the agent names another. Work across folders is one child per folder.
