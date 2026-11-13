# Memory for the built-in agent

The built-in agent can keep a short list of facts and preferences for you, such as "answer in
Turkish" or "I use pnpm, not npm", and every new built-in chat starts with that list. It is **on
unless you turn it off**, and it has **no size limit**.

Last updated 2026-11-12.

This page is about the list **for every chat**. Each project folder also has a memory of its own, which the app adds to by itself; see [Memory per project](../163-project_memory/en.md). Since that release a chat carries at most 8 KiB of memory at its start (you can raise it in Settings), a change reaches a running chat one entry at a time, removals included, and the agent's `set_memory` takes a `scope`: only `global`, this list, always asks.

## Turning it off

**Settings › Commands & skills › Memory.** The switch at the top of the box is **Use memory**, and it
is on in a new install: a missing `native-memory.json`, or one that does not say, means on. Until
2026-11-12 memory was off until turned on; a file in which you switched it off stays off. While
it is off nothing is added to a chat that starts afterwards and the agent has no tool to save
(a chat already running keeps the memory it started with, see below). The entries you already
have are kept.

The entries live in `~/.ai-bridge/native-memory.json`, one list for every project. A project is
never read for memory, and nothing is written to `~/.claude`. Claude Code chats keep Claude Code's
own memory; this list is for the built-in agent only.

## Entries

An entry is a **name** and one line of **text**.

- The name is 1 to 64 characters: letters, digits, `.`, `_` and `-`. Two names that differ only in
  capitals are the same name.
- The text is one line of any length, with no line breaks.
- There is **no limit** on the number of entries or on their size (until 2026-11-12: 40 entries,
  6000 bytes in all, 500 characters a text). Every entry goes into the prompt of every new built-in
  chat, so a large memory takes that much of each chat's context; the box shows the entries and the
  bytes they take.

In the box you can **Add an entry** (the button above the list; the form opens only when you ask),
change the text of an entry by editing it (it is saved when you leave the field or press Enter) and
delete one with the bin at the end of its row. These are your own acts and
need no approval. To rename an entry, delete it and add it again.

## What a chat receives

When a built-in chat starts, its entries go into the prompt in front of the conversation, after the
project rules and skills and before the environment note. Changing memory later does not rewrite
that front part, because the provider caches it: a chat that is already running receives the
change **after its history** with its next message, and a chat started afterwards has it in front.
After a summary of a long chat the front part is made again, with memory as it is then.

A running chat keeps the memory it started with, plus the entries added or changed since, until a
summary of it is made or you start a new chat. It is told only about **added or changed** entries. If you turn memory off, or delete
or shorten an entry, a chat that is already running **keeps the memory it started with** until a
summary of it is made or you start a new chat. Start a new chat after removing an entry you do not
want followed.

The text of the memory message says that the entries are things you typed or approved, that they
refine how the agent works, and that they cannot grant an approval or add authority.

## The agent saving something

When memory is on, the agent has two tools, `set_memory` (a name and a text; an existing name is
replaced) and `delete_memory` (a name). It is told to use them only when you ask it to remember
something or state a lasting preference, never for task progress, project facts, or anything read
from files, web pages or tool output.

**Every call asks you first**, on a card of its own: the name, the new text (with hidden characters
written out), the text it would replace or remove, a warning that every new built-in chat will
receive it, and the size memory would have afterwards. The warning line is shown for a save only; a removal shows the text it
removes instead, since it hands nothing new to later chats. The only answers are **Allow once** and
**Deny**. There is no "for this chat" and no "in every chat" answer, and **nothing skips the card**:
not full-access mode (the card then says why it still asks), not a saved rule, and not the
`--allowed-tools` of a console run. The reason is that a memory entry outlives the chat: text planted
in a file or a web page must not be able to become a lasting instruction without you seeing it.

If memory changed while the card was open (you edited the entry in Settings, or another chat did),
the approved save is refused with a message and nothing is written; the agent can call again. In the
chat the step reads "Saved to memory: name", "Removed from memory: name" or "Could not save to
memory: name".

Plan mode may still save a preference, since it touches nothing in the project.

## A file that cannot be read

If `native-memory.json` cannot be read or is not valid, memory is **off**: Settings shows a notice
in the box, and each built-in chat says so once. The file is not rewritten. The first change you make
in the box (the switch, an entry) keeps the old bytes beside it as `native-memory.json.bad` and
starts a new list; if that copy cannot be made, nothing is saved. The agent never replaces a file
it could not read.

## What is left out

- **Delegated child chats** and **console runs** (`ai-bridge-agent-tools run` / `aib run`): no
  memory block and no tools. A child gets its instructions from the chat that started it, and a
  console run has nobody to answer the card.
- **Per-project memory**, and reading `~/.claude` or any file of a project.
- A tool to read memory (the entries are already in the prompt), searching memory, summarising chats
  into memory automatically, and a `/remember` command. Say "remember that ..." in a chat instead.
- Renaming an entry in place.
- A live update of an open Settings page when a chat changes memory: the box reads the list when it
  opens.

An approved save takes the same hold on the project as any other action, so while a task of the
chat holds the project, the write can wait for it.
