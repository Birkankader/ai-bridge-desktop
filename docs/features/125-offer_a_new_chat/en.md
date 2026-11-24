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

## Another Jira issue

A message that names a Jira issue key (`ACME-2541`) when every earlier message of the chat
named only other keys is most often other work, and on a branch made for the first issue its
commits would mix into that issue's pull request. Left to itself a model that is told to stay
quiet when unsure kept such a message here. So the request of that turn carries a short note
after your message, from the app and marked as such: it names the new key and the earlier ones,
and asks the model to offer a new chat unless the message plainly builds on this chat's work,
reading the issue first when it cannot tell. The note is there only when the app would let the
model ask (you sent the message from a window, and an earlier turn completed), only in a chat of
your own (never a delegated task), and never when the message also names a key this chat named
before. Upper-case words such as `UTF-8` or `SHA-256` do not count as keys. Nothing is written
for it: it is read from the chat's history at every request, so later requests carry it at the
same place. Whether to ask is still the model's call, and the choice is still yours.

## When it never asks

The model decides when to ask. Its rule is in the tool's own description rather than in the
system prompt, so a system prompt you edited does not lose it. The app refuses a call the rule
does not allow, and the model then carries on here:

- the chat's first message, because there is nothing for it to be unrelated to;
- after a tool that may have changed something already ran for the message (an edit, a command,
  a Git change, a Jira change, a web request, an MCP tool), because it is too late to move it.
  Reading tools may run first: reading the files, searching, Git status, diff and log, and Jira
  and Bitbucket reads, so the model can read an issue before it decides;
- a call beside other calls in the same reply; the other calls still run;
- a turn you did not send from a window, such as the next turn of a goal, and a headless run;
- a delegated task, which never has the tool.

While a goal is working and no window has the chat open, an offer is declined on your behalf
and the agent carries on here, as with any question nobody can answer.

## Always on

There is no setting. It was **Offer a new chat for unrelated messages** in Settings › Behaviour
& permissions until [New defaults](../127-new_defaults/en.md) made it always on: asking costs one click on **Continue here**
and changes nothing on its own. An `offerNewChat` value an older release saved in
`~/.ai-bridge/settings.js` is ignored.

## What is not here

- No change to Claude Code, OpenCode or other external agents. Claude Code has its own way of
  starting a new session, and AI Bridge does not ask on its behalf.
- No automatic move. Only your click moves a message, and a model that asks at the wrong time
  costs one click on **Continue here**.
- The old chat is not changed beyond the ended turn. Nothing is deleted, and the moved message
  is not removed from its history.
