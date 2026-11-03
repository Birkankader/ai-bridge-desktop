# Offer a new chat for an unrelated message

A long chat carries everything it did: the files it read, the decisions it made, the summaries
of earlier work. A message about something else entirely gains nothing from that history. It
pays for it in every request, and the model may read the new task in the light of the old one.
Claude Code notices this and asks whether to do the work in a new session. The built-in agent
now does the same.

## What you see

When your message has nothing to do with what the chat did, found or decided, the built-in
agent may ask before it starts. A card above the input says **Start this in a new chat?**, with:

- a short title the model gave the new task;
- your message, quoted (the first 2000 characters; all of it moves);
- how many attachments it has.

**New chat** (also Enter) moves the message. **Continue here** (also Escape) keeps it in this
chat, and the agent carries on with it as if it had not asked.

## What New chat does

- The turn in this chat ends at once: no further request and no Stop hook. The message and the
  offer stay in this chat's history, so you can see what happened to it.
- The window opens an empty chat in the same folder and environment and sends the message there
  as you wrote it: the same text, the same attachments, and the model this chat had chosen. It
  is sent the way a typed first message is, so it shows its own row, waits in the queue when
  the app is busy and reports a refusal in that chat.
- The new chat starts from your message alone. Nothing of the old conversation goes with it.

If you switch the window to another folder before the new chat opens, the message is not sent
anywhere new. It is still in the chat it came from.

## When it never asks

The model decides when to ask. Its rule is in the tool's own description rather than in the
system prompt, so a system prompt you edited does not lose it. The app refuses a call the rule
does not allow, and the model then carries on here:

- the chat's first message, because there is nothing for it to be unrelated to;
- after any other tool already ran for the message, because it is too late to move it;
- a call beside other calls in the same reply; the other calls still run;
- a turn you did not send from a window, such as the next turn of a goal, and a headless run;
- a delegated task, which never has the tool.

While a goal is working and no window has the chat open, an offer is declined on your behalf
and the agent carries on here, as with any question nobody can answer.

## Turning it off

Settings › Behaviour & permissions › **Offer a new chat for unrelated messages**, on by
default. Off, the tool is not in the request at all and the agent never asks. It is read only
from your global settings file, `~/.ai-bridge/settings.js` (`offerNewChat: false`), never from
a project. Only an explicit `false` turns it off. A missing value, or a file the app cannot
read, keeps it on.

## What is not here

- No change to Claude Code, OpenCode or other external agents. Claude Code has its own way of
  starting a new session, and AI Bridge does not ask on its behalf.
- No automatic move. Only your click moves a message, and a model that asks at the wrong time
  costs one click on **Continue here**.
- The old chat is not changed beyond the ended turn. Nothing is deleted, and the moved message
  is not removed from its history.
