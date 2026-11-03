# First-time notice of project rules

A repository can carry an `AGENTS.md` or `CLAUDE.md`, and the built-in agent reads those from your first message. If you just cloned the repository, you may not know they are there.

The first time the built-in agent works in a folder that has such a file, the chat shows one line naming the files, with a link to open each one. It appears once per folder.

## What to keep in mind

- It does not block anything and it does not change what is loaded. The agent treats these files as project information, not as your instructions.
- A folder with no rule file says nothing. If a later pull brings the first one, you see the line then.
- A later change to a file that was already named does not show the line again.
