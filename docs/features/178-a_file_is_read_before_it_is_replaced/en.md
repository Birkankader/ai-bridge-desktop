# A file is read before it is replaced

The built-in agent can write a whole file at once with `write_file`. A model that does this to a file it never opened writes what it supposes is there: an old version, a guess, or a shortened copy with "the rest stays the same" where your code was. In Ask mode the approval card is then the only thing between your file and that guess; in Bypass permissions nothing is.

Now the agent has to read a file before it can replace it, as in Claude Code.

## What changes

- **Replacing an existing file needs a read first.** `write_file` on a file that exists is refused, before any approval card, unless this chat has read the file with `read_file` or written it itself. The agent is told why and reads the file, or changes only part of it with `edit_file`.
- **The same holds in a patch.** An `apply_patch` entry that writes a whole existing file is refused the same way, and then nothing of the patch is written.
- **A read counts for the whole chat.** A file read in an earlier message, before the app was restarted, or before the chat was summarized still counts.

## What does not change

- A **new file** can be written at once.
- **`edit_file`** needs no read: its old text has to match the file exactly, so it cannot replace text it has not seen.
- A **delegated task** reads for itself: what the lead read does not count for it.
- The approval card still shows the change against the file as it is now, and a file that changes while the card waits is still refused.

## Where it lives

`native/tools/read_first.rs` and the check in `native/tools/files.rs`; see "A file is read before write_file replaces it" in [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md).
