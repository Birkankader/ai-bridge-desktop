# A built-in chat goes on when you leave it

A built-in chat used to stop 30 seconds after no window was looking at it. Move to another chat
while the agent worked, open one of its child chats, or switch environment, and the turn, every
subagent under it and the approval card it waited on were cancelled behind your back. A task
team that was meant to run for an hour ended the moment you looked away.

Now a window only watches. A built-in chat keeps working until its work ends or you stop it.

## What goes on

- **The turn and its whole tree.** The running turn, the subagents it started and their own
  children carry on while you are elsewhere, for as long as they need.
- **A card that waits for you.** An approval card or a question stays open. The chat's row in the
  sidebar says **Waiting for you**, now also for a card of the main turn itself, not only of a
  subagent, and the card is there when you come back.
- **Queued messages.** A message waiting to be sent keeps the chat alive between two turns, so it
  is sent when the turn before it ends, as if you had stayed.
- **A summary in progress.** Compacting a long conversation finishes even if you leave while it
  runs.

Coming back to the chat shows it as it is now: the transcript is read again and the stream goes on
where it is.

## What still stops it

- **Stop**, in the chat or for the whole tree.
- **Deleting the chat.**
- **Quitting the app.** The chat then says its turn was interrupted, and a goal that was working
  comes back at the next start, as in [A chat that runs for days](../103-working_without_interruption/en.md).

Once nothing runs and nothing waits in the queue, a chat no window watches lets its resources go
within about 30 seconds, as before.

## A message that cannot be drawn

One message the screen cannot draw no longer takes the whole chat with it. Its row says **This
message could not be shown. The rest of the chat is unaffected.**, and every other row, the
composer and the stream keep working. The record itself is unchanged, and the conversation tools
still show it in full.

## Under the hood

Several journal fixes landed together, so a chat that runs for days keeps a record that opens
again exactly as it was written:

- Every writer of a chat's journal, the turn, a restore, a revert, a summary, a goal and a child
  task, now shares one open handle of that journal, so two of them can no longer write records
  with the same sequence number.
- A summary that finishes after the conversation moved on is dropped instead of cutting newer
  records off.
- Attachments are recorded once in the form they are stored in, and a message moved to a new
  chat takes its original attachments along.
- A capture of the workspace at the end of a turn counts the time it waited for the lock against
  its own budget, so a slow disk cannot hold a turn open past it.

## What is not here

- **Claude Code chats are unchanged.** The CLI process of a Claude Code chat is still ended 30
  seconds after no window watches it, and resumes from its own transcript on the next message.
- **Broken journals are not repaired.** A journal an older release already wrote with a repeated
  sequence number is read as before; repairing such files waits for a decision.
