# Regenerate the last reply, and edit the last message

A reply on the built-in agent sometimes goes wrong: the model took a wrong turn, the provider
failed halfway, or the message itself had a typo. Until now the only way back was **Fork
conversation** (a new chat) or **Undo this turn** (a new chat with the message in its box). Two
things now work in the same chat:

- **Regenerate** under the last reply sends your message again.
- **Edit and resend…** in the menu of the last message turns it into an editor and sends the
  edited text.

Both take the last turn back first. They are not a version tree: there is no "2 of 3" to flip
through, and the earlier reply is not kept on screen.

## Regenerate

When the chat is idle and the last message has been answered (or the turn failed, was stopped or
ran out of budget), a quiet **Regenerate** line with a circular arrow appears under the last
reply. Clicking it:

1. Opens the same restore dialog as **Undo this turn**, in its own words. It previews the files
   this turn changed and asks before writing them, with **Restore and regenerate**. If the turn
   changed no file, it does not ask at all: it closes and goes straight on. Cancelling stops
   everything and the chat stays as it was.
2. Once the files are back, sends the same message again, with the same attachments (the exact
   stored bytes, not the files as they are on disk now).

In the transcript the earlier reply disappears and one line stays in its place: **An earlier reply
to this message was replaced. It stays in the chat's journal.** The new reply streams below it.

## Edit and resend

Open the ⋮ menu on the last message and pick **Edit and resend…**. The message becomes a text
box. **Send** (or Ctrl/Cmd+Enter) runs exactly what Regenerate runs, with the edited text;
**Cancel** (or Esc) closes the editor and changes nothing. The message keeps the attachments it
had; they cannot be changed in the editor. If you cancel the restore dialog, the editor stays
open with your text.

## What "taking the turn back" means

Nothing in the chat's journal is edited or removed. The core writes one new record,
`turn_withdrawn`, after the turn's end, and then starts an ordinary new turn with its own
identity. From then on every record of the earlier turn (your message, the reply, its tool calls
and results, its notices) is left out of what the model is sent, so the model sees the
conversation as if that turn had not happened, while the files were put back by the restore.
The earlier turn is still in the journal and in the technical details, in search, and in an
export.

Commands the turn ran and MCP tools it called are not undone. The restore dialog says so, as it
does for **Undo this turn**; the model is not told about them any more.

## When it is not offered

The buttons are drawn only for the last message of a built-in chat that is not running. The
core also refuses, with a message in a toast, when:

- the chat is busy: a turn is running or queued, or a summary or a restore is in progress;
- the message is not the last one, is unknown, has not ended, or was already replaced;
- the message was not sent by you (a goal's turn, a headless run);
- the turn started tasks, proposed a task plan or set a goal, or a goal is still working;
- a tool of the turn may have changed something outside the chat (an unsure MCP result);
- the chat was summarized after this turn began;
- the message carried a team template;
- the chat is a child chat.

In those cases **Fork conversation from here** and **Undo this turn** are still there.

## What is left out

- No sibling versions to browse, and no way to bring the replaced reply back.
- Only the last message. Older messages keep Fork conversation and Undo this turn.
- Chats on Claude Code and the other external agents: their equivalents are Fork and Rewind.
- Changing attachments while editing.

If something fails after the earlier turn was withdrawn (for example the provider settings
changed), the chat simply has no reply to that message yet. Nothing is lost: when the send is refused, the message is put back in the message box (if it
is empty), and the journal keeps it either way; send it again as usual.
