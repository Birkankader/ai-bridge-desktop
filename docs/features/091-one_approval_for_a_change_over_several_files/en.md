# One approval for a change over several files

A change that spans several files no longer means a run of separate approval cards. The built-in agent can send them together with `apply_patch`, and you approve the whole change once, seeing every file and its diff.

## What changes for you

- **One card, every file.** The card lists each file with its diff, and new files are marked. Allow once, or auto-approve file edits in this chat as for a single edit.
- **All checked first.** Before anything reaches you, every edit is checked: each piece of old text must match exactly once. If one does not, the agent gets a clear per-file error, you see no card, and nothing is written.
- **Checked again before writing.** If a file changed after you saw the card, the whole patch stops before its first write.
- **Restore covers it.** Each file gets the same checkpoint as a normal edit, so Restore brings them all back, and files the patch created are removed again.
- **Changes bar and review.** Each file of the patch has its own row, with its own diff.

## What to keep in mind

- **A write can still fail midway**, for example when another program changes or locks a file between two writes. The agent is told exactly which files were written and which were not, and the review shows only the written ones as applied. Files already written are not rolled back on their own; Restore does that when you ask.
- **If the app dies during a patch**, the next start treats it as an uncertain change, as it does for any write, and asks for inspection before the agent goes on.
- **Plan mode cannot patch**, and a patch cannot touch `.git`.
