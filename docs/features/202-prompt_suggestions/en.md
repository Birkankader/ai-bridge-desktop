# The built-in agent suggests your next message

When a turn ends, the next message is often obvious: "yes, run the tests", "commit this", the answer
to the question the agent just asked. Claude Code shows such a guess greyed out in its prompt box, and
the built-in agent now does the same: the composer shows the message you are likely to send next, and
one key puts it in the box.

Last updated 2026-11-26.

## How it works

1. A built-in chat's turn ends with a reply.
2. A moment later the empty composer shows a suggestion in grey where its placeholder was, with
   **Tab to use the suggestion** under it.
3. **Tab** or the **right arrow** puts the suggestion in the box, with the cursor at its end. Change it
   if you like; **Enter** sends it. Nothing is ever sent without your Enter.
4. Start typing something else and the suggestion goes away. It does not come back for that turn.

On a touch screen or with the mouse, the **Tab** line under the box is a button that does the same.

The suggestion also goes away when a new turn starts (a queued message, a scheduled one, a goal's
next turn) and when you open another chat. It is never saved: the chat's history does not hold it,
and a window that loads the chat again shows the usual placeholder.

## When there is none

The app asks for a suggestion only where you are the one who goes on, as Claude Code does:

- Not in **Plan mode**: the plan's own card is the next step there.
- Not while the chat's **goal** is working (`/goal`): the goal goes on by itself.
- Not for a **child chat** a team or `delegate_task` started.
- Not for a turn that ended in an error or was stopped, and not for console runs (`aib`).
- Not when the model has no clear next message to offer: then the box shows its usual placeholder.

A suggestion that would only repeat your last message, or that is a whole paragraph instead of a
message you would type, is left out.

## What it costs

Each suggestion is one short request to the chat's provider after the turn, without tools: the
profile's side model when it has one (Settings › Agents & models › Helper models), the chat's model
otherwise, asked to think as little as it can. It reads your last message and the end of the agent's
reply, nothing else. It runs after the turn has ended, so the chat never waits for it, and a request
that fails or takes longer than 30 seconds simply shows nothing.

## Turning it off

Settings › Chat & notifications › **Prompt suggestions**. The switch is saved for all projects, as
`promptSuggestionEnabled` in `~/.ai-bridge/settings.js`, the same key Claude Code uses in its own
settings. A project's settings never turn it on or off.

Chats with Claude Code, OpenCode or DeepSeek Harness do not show suggestions yet.
