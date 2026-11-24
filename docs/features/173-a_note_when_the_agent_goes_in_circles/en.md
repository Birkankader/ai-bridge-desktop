# A note when the built-in agent goes in circles

A turn of the built-in agent runs until you stop it ([A built-in chat runs until you stop it](../082-a_turn_runs_until_you_stop_it/en.md)). Sometimes a model loses its way and keeps doing the same thing: it reads the same file, runs the same failing command or tries the same edit again, and gets the same answer every time. Nothing else ends that, so the app now tells it.

## What you see

When the agent makes the same call three times in a row and gets the same result each time, one quiet line appears in the chat:

> The agent made the same call (read_file) 3 times in a row and got the same result each time. The app told it to change its approach.

The app also notices a cycle: two or three calls in turn that come round three times with the same results, such as an edit that does not apply followed by the same test failing. The line then names the calls in their order (`edit_file → run_command`).

## What the agent is told

From its next request on, the agent reads a note at that place in the conversation: its last calls repeated the same thing, calling them again unchanged will return the same thing, and it should work with what they returned, change its arguments or its approach, or stop and say what blocks it.

- **The turn is not stopped or paused.** Nothing waits for you, and Stop works as always. The note only says what happened.
- **"The same" means the same tool, the same arguments and the same result.** A file that changed between two reads, a command whose output changed or different arguments are not a repeat. Arguments sent in another order count as the same.
- **One note, then quiet.** Another note comes only after three more repetitions, numbered so the agent can tell it has been told before. A message you send into the running turn starts the count again, and so does every new turn.
- **Subagents get it too**, in their own chats.
- **It costs no cache.** The note is written into the chat's journal once and stays at its place, so later requests send the same history and what the provider cached still holds.

## Where it lives

The core writes a `repeated_calls` record (`names`, `times`, `toolCallIds`, `notice`) before the request that follows the third repetition (`native/repeat_guard.rs`); the provider view turns it into the note after that tool group (`compaction/context.rs`), and the window draws the line from the same record.

## Not yet

- The note is a suggestion: a model that ignores it keeps going until you press Stop, with another note every three repetitions.
- A repeat whose result differs by a detail, such as a time in a command's output, is not caught.
- Not measured against a live gateway yet: tested with a scripted provider.
