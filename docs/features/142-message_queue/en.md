# A queue you can edit, that outlives a restart

A message you send while a reply is still running waits in the **queue bar** above the composer.
That bar already let you send a waiting message now, reorder, merge and remove. It now also lets
you **edit** a waiting message, keeps a built-in chat's waiting messages across a restart, and
gives the send key a choice of what to do while a reply runs.

## Edit a waiting message

Open a row's **⋮ Message actions** and pick **Edit**. The row's text becomes a text box:

- **Enter** or **Save** saves it, **Shift+Enter** adds a line, **Escape** or **Cancel** closes the
  box and changes nothing.
- Only the text changes. The attachments, the model and the permission mode the message was sent
  with stay as they are, and the message keeps its place in the queue.
- A message needs text or an attachment, and a slash command stays a slash command (a message
  cannot be turned into one, or the other way round), because a command runs differently. The bar
  shows the reason when a save is refused.
- It works the same for the built-in agent and for Claude Code, OpenCode and DeepSeek chats.
- Every window showing the chat, including a paired device, sees the new text.

If the message **started before your edit reached it**, the save is refused and your text is not
lost: it is put in the composer when the composer is empty, and copied to the clipboard when you
already have a draft there. The bar tells you which.

## Waiting messages survive a restart (built-in agent)

While a built-in chat has waiting messages, they are also kept in the chat's folder, in
`~/.ai-bridge/native-sessions/…/<chat>/queue.json`. If AI Bridge is closed, updated or restarted,
or you use **Restart the core**, they are still there afterwards:

- They come back in the queue bar under **From before the restart**, as **held** messages.
- **Nothing is sent by itself.** The turn they were waiting behind was cut off, and the permission
  mode may have changed since you wrote them, so you decide.
- Each held message has **Send**, **Edit** (the edited text is what **Send** then sends) and
  **Remove**. **Send all** sends them one after the other, in order, and stops at the first one the
  chat refuses.
- A held message is sent with the permission mode the composer has **now**, never the one it was
  written under, and with its attachments and `/goal` condition as you sent them.
- Held messages stay until you send or remove them, across as many restarts as it takes. Deleting
  the chat deletes them.

What is not kept:

- The queues of **Claude Code, OpenCode and DeepSeek** chats. Their program owns the conversation
  and re-reads its own transcript at the next start, and a replayed prompt could be sent twice.
- A waiting message larger than **32 MiB** (a few very large images). The file as a whole stops
  taking messages at **64 MiB**. These are left out and noted in the log by chat id, never by
  content.

A message you send is in this file **before** the chat says it was accepted, and it stays there
until the start of its turn, with its text and attachments, is saved in the chat's own history.
So whenever the app stops after a send was accepted, the message comes back exactly once: either
in the chat's history (its turn had started; a tool that turn had begun is not run again) or as a
held message. If the disk refuses the file, the send itself is refused with the reason and nothing
starts; your text stays in the composer.

The same holds while the disk refuses the chat's history and its records wait in memory: the message
stays in the file until the start of its turn is saved, even if you press **Stop** or the app
restarts its core meanwhile. A restart does not hold a message whose turn has already started, so
it is never sent twice. If the app then closes and neither the history nor the file it sets
unsaved records aside in can be written, the message comes back as a held message.

`queue.json` is the app's own file. A copy that cannot be read is kept as `queue.json.bad` and the
chat simply has no held messages. It is not exported with a chat and not copied by a fork.

## What the send key does while a reply is running

**Settings › Chat & notifications › While a reply is running, the send key** chooses what Enter does when a reply
is already running (when you send with Ctrl/Cmd+Enter, that key does it):

| Choice | What happens |
|--------|--------------|
| **Adds the message to the queue** (default) | Same as before: it waits its turn. |
| **Sends it now, after the current step** | The queue bar's **Send now**. The built-in agent ends its reply at its next step and starts this message; Claude Code takes the message into the running turn. |
| **Stops the reply and sends it** | The same as Alt+Enter below. |

A slash command, or a message the agent refuses to take now, simply stays queued. The setting can
be set per project like the send key.

## Alt+Enter: stop the reply and send

**Alt+Enter** always stops the running reply and sends the message, whatever the setting says. It
works with either send key. When no reply is running it sends like Enter. Holding Alt together
with Ctrl on a key that sends (Ctrl+Alt+Enter) stops the reply too.

It is not the same as Escape or the Stop button:

- Only the **running reply** is stopped. The **other waiting messages keep waiting**, behind the
  one you just sent, which goes to the front of the chat's queue.
- On the built-in agent, the chat's **background processes keep running**. Stop and Escape end
  them.
- A summary the app is making of a long chat is not interrupted: the message waits at the front
  and starts as soon as the summary is done.
- If the reply was working toward a goal, it behaves as it does when you press Stop.

The same action is in the queue bar: **Stop and send** in a row's **⋮ Message actions**, shown
while a reply of this chat runs. Its tooltip says what it does.

Alt+Enter is listed in **Settings › Keyboard shortcuts** among the fixed keys, so no action can
be rebound to it.
