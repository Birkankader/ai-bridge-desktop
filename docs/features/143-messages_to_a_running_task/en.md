# Messages to a running task

When the built-in agent starts a task in a child chat, you can watch it and stop it. A task that is
running now also has a **message box** under its conversation, so you can steer it without stopping
it: "use the other file", "skip the tests for now", "that is the wrong folder".

Last updated 2026-11-05.

## Writing to a task

Open a running task from the session rail (a chat started by another chat). Under the conversation
there is a box labelled **Message this task…** with a **Send** button.

- **Enter** sends, **Shift+Enter** adds a line. The box is plain text: no attachments, no `@`
  mentions, no model or mode pickers.
- A message that starts with `/` is refused with **Commands cannot be sent to a task.** A slash
  command belongs to a chat, not to a task.
- A message can be at most 16,384 characters, and up to **4** messages can wait at the same time.
  When a message is refused, the reason is shown under the box and your text stays in it.
- It works from a paired device too, like sending a message in any chat.

## When the task reads it

The task reads your message **after its current step**, never in the middle of one:

- If it is waiting for the model's reply, the message goes in before the next request.
- If it is running tools, or is waiting on an approval card, the step finishes first (answer the
  card as usual), and the message is read before the next model request.
- The message never interrupts a tool and never ends the task. This is different from sending a
  message to a normal chat while it works: there the reply is ended to start your message. A task
  has a lead waiting for its result, so it is never ended just to read you.
- If the task has finished its answer while your message waits, it is asked for **one more step**
  with your message, so the message is not lost because the model happened to stop.
- A task that has used its last request cannot read anything more: your message stays waiting and
  comes back to you when the task ends (see below), instead of appearing as if it had been read.

While it waits, the message shows under the box as **Waiting for the task's next step** with
**Withdraw**, which puts the text back into the box. Once the task reads it, the message appears in
the conversation as your message, and stays there when you reopen the chat.

## If the task ends first

If the task ends before it reads your message (it finished with no request left, you or the lead
stopped it, it failed or the app is closing), the text **comes back into the box** with the line
**The task ended before it read your message.** Nothing is sent later. A task that has ended shows no
box; it keeps the usual notice and says: **To say more to this task, ask the lead agent to follow
up on it.**

Waiting messages are kept in memory only. A task that is running when the app closes does not
survive the restart either (it is shown as interrupted), so there is nothing to send afterwards.

A message you write to a task that has not started yet (it is queued) and then stop comes back the
same way.

## What the lead sees

The parent chat is told only **that** you wrote to a task, not what you wrote: the task's entry
among the subtasks carries `userMessages`, the number of messages the task read. A lead that sees it
knows the result may answer a redirected request rather than exactly what it asked for.

## What is not possible, and why

- **A finished task cannot be written to from its own chat.** Continuing a finished task is the
  lead's `follow_up_task`: it needs the lead's group, its worktree rules and its budget. Ask the
  parent chat to follow up.
- **A task cannot be taken out of its parent's turn.** Tasks live inside the turn that started
  them; a task that ran on its own after the parent's turn would be an architecture change and is
  not part of this.
- **`UserPromptSubmit` hooks do not run for these messages.** Hooks stay with the chat you are in.
- **The list of waiting messages is shown only by the window that sent them.** If you leave the
  task's chat and come back, or open it in a second window, while a message waits, that list is not
  shown (so **Withdraw** is not offered) until it changes. The message is still read by the task, or
  comes back to the box when the task ends.
- **Look at a turn step by step** does not show these messages as a step. They are in the task's
  conversation and its journal as `steer_message`; that view lists only the events it already
  knew.
- Tasks of Claude Code, OpenCode and DeepSeek (opened read-only from the parent) have no box.
