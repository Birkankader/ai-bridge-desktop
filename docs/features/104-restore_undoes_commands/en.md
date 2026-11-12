# Restore undoes what commands changed

Restore used to cover only the files the built-in agent's file tools wrote. A file a command changed, such as a formatter's or a code generator's, stayed changed. Now each built-in turn snapshots its Git folders at its start and at its end, and Restore covers those files too.

## How it works

- The preview lists files changed by commands next to the agent's own edits, and you confirm as before.
- A file you changed after the turn is a conflict and is left for you to decide.
- The preview says, for each folder, what the snapshots covered, what they skipped and what a restore cannot undo.

Your repository stays as it was. Snapshots use a private index and object store in the chat's own folder, and never touch your index, refs, stash or hooks.

## What to keep in mind

- Only Git folders get snapshots. A folder outside Git still has the file tools' checkpoints and nothing more.
- Plan-mode turns and subagents take no snapshots. Neither does a turn you stop before its starting snapshot is done: Stop does not wait for it, and such a turn has changed nothing.
- These are skipped and named in the preview: untracked files over 2 MiB, tracked files over 64 MiB, links and nested repositories.
- A snapshot gets 10 seconds per folder. A folder with more than 300,000 files is not tried. After three timeouts in a row, that chat stops trying for that folder.
- The starting snapshot no longer holds up the answer. It is taken while the agent already reads and thinks, and only the first step that can change a file (an edit, a command, an MCP tool, a subagent) waits for it. In a large repository the agent used to start each of a chat's first turns about 11 seconds late.
- A command's other effects are not undone: a database it changed, a package it published, a file outside the folder.
- A chat keeps 32 turns of snapshots once it passes 40, and halves them past 512 MiB. Older turns can then restore only what their file checkpoints hold.
- A file you ignore only through your global Git ignore file counts as untracked here.
