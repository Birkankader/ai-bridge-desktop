# The built-in agent works the screen faster

When the built-in agent uses your computer, most of the time goes into waiting for the model, not into the clicks. Two changes make that wait shorter.

## Steps start while the model is still writing

The agent sends several screen steps in one go: click here, type this, press Enter, then look. Until now nothing moved until the model had written the whole list. Now the first step runs as soon as the model has written it, and the others follow while it writes the rest. The look at the screen still comes once, at the end.

This happens only where a finished list would have run without asking you anyway:

- **Full control of the computer** is on, or the chat is in Bypass permissions. With approval cards, you still see the whole list on its card before anything moves.
- The chat is not in plan mode.
- You have no `PreToolUse` hook that matches the call, because a hook has to see the whole call first.
- It is the first thing the reply does. A call that comes before it runs first, as always.
- The chat is not a delegated task and has none running.

If the reply breaks off after some steps ran, they are not done twice. The agent is told exactly which steps ran and goes on from there, also after you press Stop or the app closes in the middle. If a step fails, the rest of the list is not run and the agent sees the screen as it is.

## Less thinking while it only works the screen

Clicking through a form does not need the same thinking as changing code. After two replies in a row that only worked the screen, the built-in agent asks the model for the next ones at low effort. As soon as it does something else, such as reading a file or running a command, your own setting is back. The first look at the screen and the plan made from it are always thought out as you set it.

- On a Chat Completions profile this lowers **Reasoning effort**, when you set one above low.
- On an Anthropic Messages profile it asks for low effort, whether you set one or not, because those models have a level of their own.
- A model that does not know the setting is asked again without it, and the app remembers that for an hour.

Low effort can miss things on a crowded or unusual screen. If that happens, turn off **Settings › Computer & remote access › Quicker screen steps**. It is a global setting and on by default (`computerUseLowEffort` in `~/.ai-bridge/settings.js`).

## What stays the same

- The agent still waits until your mouse and keyboard have been still for a moment, and stops when you take them.
- Claude Code and the other agents use the same screen tools, but they send their steps their own way, so these two changes are for the built-in agent only.

See also [The built-in agent can use your computer](../078-built_in_agent_computer_use_and_recovery/en.md) and [Computer use reads the screen as numbered controls](../211-computer_use_snapshot/en.md).
