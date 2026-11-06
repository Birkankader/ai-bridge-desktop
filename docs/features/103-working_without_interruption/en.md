# A chat that runs for days

The built-in agent is meant to keep working when you leave it alone for days. Small failures no longer end a turn, and a closed app or a sleeping machine no longer ends a goal.

## What keeps going by itself

- **Your machine stays awake while an agent works.** The system does not go to sleep on its own while a turn of any agent runs (the built-in agent, Claude Code, OpenCode or DeepSeek, children included), and may sleep again as soon as nothing is running. The screen may still turn off.
- **A goal comes back after a crash or a restart.** A goal that was working when the app ended goes on a few seconds after the next start, in the permission mode it had. If more than a day has passed, it arrives paused with a line that says so, and Resume is one click away. A goal you paused or finished stays as you left it. Closing the app does not count as you stopping a goal.
- **A provider outage is waited out.** If the gateway cannot be reached, the turn waits and tries again for as long as it takes. A refusal, such as a revoked key or a missing model, is not an outage: it stops the turn and tells you why.
- **A reply cut off in the middle is kept.** When a long reply breaks off, what arrived stays in the chat and the model goes on from it.
- **A full conversation is shortened.** If the conversation no longer fits and cannot be summarized, the longest tool results are cut in steps and a notice says so. The originals stay in the chat's history.
- **A call that may have run is not sent again.** If a tool or MCP call was cut off and nobody can say whether it ran, the model is told so and carries on. It decides what to check first, and the call is never repeated by itself.
- **A full or locked disk does not end the turn.** The chat's records wait in memory, in order, and a line above the message box says so. Nothing is lost or written twice when the disk works again. The agent starts no edit or command until what comes before it is saved, so it waits rather than acts without a record.
- **An approval that went stale goes back to the model.** If you moved to plan mode or a folder moved while a card was open, the action does not run, and the model hears why and goes on.
- **A command that misbehaves is still a result.** If its output cannot be read, the model gets what arrived so far with a note. If it was told to stop and did not end, the model is told it may still be running, with its process id.
- **A scheduled message survives a restart.** Every chat's scheduled messages are armed again when the app starts, without opening the chat first.
- **A long chat does not slow down turn by turn.** Between turns the app keeps the chat's records in memory and only checks the file's size and times before the next one, so a chat that has run for days does not read its whole history again at every step. The history is checked from where the last check stopped, not from its start, and what a turn looks up in it (its last start, the goal, the plan, notices already given) is found by kind instead of by reading every record. Each summary is checked once, not again at every request. On Windows this also spares the wait while the virus scanner reads a large file that was just written. If anything else changed the file, such as a headless run of the same chat, the next turn reads it from disk as before.

## What to keep in mind

- Held records have limits. Up to 64 MiB wait in memory; past that the turn pauses until the disk works again. If you close the app meanwhile they go to a file next to the chat and return at the next start. If the app crashes while the disk refuses, what was waiting in memory is lost, but no action began without its record, and the message whose turn it was comes back as a held message to send again.
- Permission modes come back as they were. A goal that ran in Bypass permissions goes on in Bypass permissions after a restart, if the restart came within a day.
- Keeping the machine awake needs no permission and ends with the app. **Keep the computer awake** in Settings › About & diagnostics chooses when: *While an agent works* (the default), *While AI Bridge is open*, which a scheduled message or a paired phone needs, or *Never*. It is saved for all projects as `keepAwake` and takes effect at once.
- A goal still spends tokens. It stops at its condition or when you pause it, not by itself after some number of days.
- The records of the four chats that ran last stay in memory between turns, and leave it when the chat is deleted or the app quits. A turn still costs a little more as a chat grows, far less than before.
