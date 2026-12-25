# Agents that are not installed step aside

AI Bridge runs its own agent, and it can also run Claude Code, OpenCode, DeepSeek Harness and Codex when they are on your
computer. Until now every one of them was listed everywhere, installed or not, so a new install showed four agents of
which only one worked. Now the optional agents are listed only when they are found, and the others are one click away.

## Settings › Agents & models

- **Default agent for new chats** offers AI Bridge and the agents found on this computer.
- The **agent switch** under it shows the same agents, plus the one your new chats start on and the one on screen.
- **Set up another agent** after the switch opens a short list of the rest, each with what the check found (**Not found**) and
  **Show setup**. That opens its settings, where **Install** or a location is, and its tab stays for the visit.

An agent you chose as the default stays chosen when it is not found, and the row says so: **Claude Code (not
installed)**. The app never changes your setting for you; pick another agent, or install it.

## A chat on an agent that is not there

A chat keeps the agent it started on. When that agent is not found on this computer, a line above the message box says
so, with **Set up the agent** (its page in Settings) and **New chat**. You can still type and send; the agent's own
error then says what went wrong.

Only a check made in this window counts for that line: it never shows while the check is running, and never from what
an earlier check remembered. A chat on AI Bridge asks nothing.

## How the app knows

The app asks once per window which agents are installed (it runs each one's `--version`), shares that answer between
Settings and the chat, and asks again after an install, when you press **Check again**, and on a visit a few minutes
later. It remembers the last answer on this computer, so the next visit lists the same agents before its own check
answers. It is not in your settings and nothing is sent anywhere.

- Before the first answer, the list has AI Bridge and your default agent; the answer can only add to it.
- An agent is not taken off a list while you look at it. One you uninstall goes from the list at your next visit.
- When the check fails, nothing is marked as missing: **Set up another agent** shows the error and **Check again**.
- Search still finds every agent's settings, and opening a result shows that agent's tab.

See [Agents & models](../075-agents_and_models/en.md).
