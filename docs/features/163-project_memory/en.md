# Memory per project, and notes the app learns by itself

The built-in agent now keeps two memories. **Memory for every chat** is the list you already had
([Memory for the built-in agent](../145-user_memory/en.md)). **Project memory** is new: each project
folder has its own, a chat reads the memory of the folders it works in and no other, and the app
adds to it by itself when a command fails and is then fixed, so the next chat does not make the same
mistake.

Last updated 2026-11-26.

## Which memory a chat reads

| The window | What the chat reads | Where a save goes |
|---|---|---|
| **Chat** (no project) | Memory for every chat | Memory for every chat |
| **Code**, one folder | Memory for every chat, and that folder's memory | The folder's memory, unless the rule is for every chat |
| **Code**, an environment with several folders | Memory for every chat, and the memory of each of its folders | Each of its folders, unless the rule is for every chat |

A folder's memory belongs to the folder, not to the environment it was opened in. An environment
that holds `acme-j` and `acme-j-advent` writes what it learns into both; opening `acme-j` on its
own later finds its memory filled, and opening `acme-w` never sees any of it.

A folder is recognised by its Git remote (the host and the path, never the address itself, which may
hold a user name) plus where the folder sits inside the repository, so a second clone of the same
repository finds the same memory and two folders of one monorepo keep theirs apart. A folder without
a remote is recognised by its path. When a remote is added later the folder still reads what it saved
before. Nothing is merged or moved by the app.

## Rules and notes

An entry of a project's memory is one of two things.

- A **rule** is something you stated or approved: "run the tests through `build.sh`", "never push".
  Rules go in front of every chat of the project.
- A **note** is something that went wrong and what fixed it. Notes are dated, the agent is told they
  may be outdated, and most of them are not in front of the chat at all: a note is delivered when it
  matches what is happening.

## What the app learns by itself

At the end of a turn the app looks at the commands the agent ran in it. Two shapes make a note:

- A command failed with an error, and **another command worked right after**, with no file changed
  in between: `cargo test --workspace` failed, `bash ./scripts/build.sh desktop-test` worked. The
  two must be about the same thing; a command that only looks around (`ls`, `git status`) replaces
  nothing.
- A command failed with an error, files were changed, and **the same command passed**. The note says
  which files.

The same command passing with nothing changed is a flake and makes no note. A command that only
exits non-zero without naming an error (a search that found nothing), a timeout, and a command that
was given a secret make no note either. A turn makes at most three notes.

The note is written at once from a fixed form, so the turn never waits for it. One extra request to
the profile's side model (the chat's own model when the profile has none) may then word it better,
or say it is not worth keeping; when that request fails, the note stays as it was. That request reads
the two commands, the error lines and your message, and nothing a web page, an MCP server or the
screen returned. It is made only in a turn that gave a note.

A folder that names another project's remote and was never confirmed writes a note it learns under
its own path instead, because no card is asked for a note (see Saving and approval).

The chat shows a line when a note is saved, with **Undo**. The same error seen again in a later chat
does not make a second note: the first one is marked as seen again.

### What a turn taught, in words (new on 2026-11-25)

A command can only teach what a command shows. When you correct the agent in words ("no, run the
tests through the build script"), or a turn struggles through several failed commands before one
passes, the app asks once, after the turn has ended, what that turn taught:

- It asks only after **a correction or a lasting preference** in your message (words such as
  *don't*, *never*, *always*, *instead*, *from now on*, *yanlış*, *yapma*, *asla*, *bundan sonra*,
  *yerine*), or after **a struggle**: at least two failed commands, and the turn's last command
  passed. Any other turn costs nothing.
- One request goes to the side model (the chat's own model when the profile has none). It reads your
  message, the end of the agent's reply before it, the end of this turn's reply, the commands with
  their exit codes and first error line, the files that were changed, and up to five notes the
  folder already has (the ones closest to your message first, when there is an embedding model). It
  answers with at most two actions: add a note, replace one of the notes it was shown (which is also
  how two notes become one), or skip.
- What it saves is always a **note**, never a rule: a note is delivered when it matches, while rules
  stay what you state or approve. A new note that says nearly what a note of the folder already says
  marks that one as seen again instead.
- It is saved like a note learned from a command: no card, and a line in the chat with **Undo**.
  When the turn read a web page, an MCP server's answer, the screen or a delegated task's result,
  every action waits under **Waiting for you** in Settings instead. The line in the chat then says
  that the notes were left for you to approve, and leads there.
- The chat is idle while it is asked; the request ends after a minute, and a failure changes nothing.

Three switches in **Settings › Memory** turn this off: **Save notes automatically** (all of it),
**Let the side model word them**, and **Learn from corrections and struggles**.

## When a note is delivered

The agent is not asked to look memory up; the model this app is used with does not call a tool
nobody asked it to call. The app delivers a note instead:

- when **a command fails** and its error lines are like the line the note was learned from,
- when the agent first works in **a folder the note is about**,
- when **your message names** an entry's name or one of its folders word for word,
- when the agent **reads or changes a file** the note is about (new on 2026-11-25),
- when **your message is about the same thing** as the note, by meaning (new on 2026-11-25).

A delivery is at most three entries and 1.2 KiB, a chat receives at most 6 KiB of them between two
summaries, and an entry is not delivered twice before the next summary unless it changed. The chat
shows a quiet line naming what the agent was reminded of, and why. A note about folders that no
longer exist is not delivered.

**By file.** A note the app learned after files were changed keeps those files (at most twelve,
relative to the project folder). When a later step reads, edits or writes one of them, the note comes
with that step's result.

**By meaning.** When the chat's profile has an embedding model (Settings › Agents & models ›
Embedding model, the same one search by meaning uses), the app turns each entry's summary into a
vector once and keeps it beside the entries, and turns your message into one at the start of the
turn. A note whose vector is close enough to the message's (a likeness of 0.6 or more) may be
delivered, at most two of them a delivery, and always after the reasons above. The model can match a
Turkish question to a note written in English. Only the first request of a turn waits for the
message's vector, and for at most two seconds from the start of the turn; a gateway that is slow or
down means no delivery by meaning in that turn, never a slower turn. Making the vectors spends the
gateway's quota: one request for your message each turn, and one for each new or changed entry.
Without an embedding model, delivery works as before.

### When a note did not help (new on 2026-11-26)

A note is only worth its place when it helps. Two things now tell the app that one does not:

- **You say so.** The quiet line that names what the agent was reminded of has **Details**, which
  lists each entry with **Not helpful**. A note you mark is no longer put in front of new chats and
  is delivered only when your message names it; the mark is shown as **Not helpful** in Settings ›
  Memory. **Undo** on the same line, or **Helpful again** in Settings, takes it back, and saving the
  entry again (by you, the agent or the app) clears it too. A rule you mark still goes in front of
  every chat, since you stated it. The app refuses the mark, with the reason, when the entry was
  changed after the chat was shown it.
- **The command says so.** A note delivered because a command failed is judged by the next run of a
  command with the same first words: it passed or it failed. A run that timed out or hit its output
  limit says nothing. After three failed reruns and not one that passed, the note is ranked below
  the others and marked **Not helpful** in Settings; it is still delivered, and nothing is deleted.
  Settings shows each note's count as **Passed on rerun: 1 of 4**. A note whose words change
  starts counting again.

## What every chat carries, and what it costs

Memory has no limit on disk: any number of entries of any size, and nothing is refused or deleted.
What has a ceiling is what a chat carries **in front of every request**, because a chat may run for
days and every request pays for it:

- At the start of a chat, at most **8 KiB** (you can set 4 to 64 KiB in Settings): the rules for
  every chat, the rules of the chat's folders, and the folders' most recently confirmed notes. It is
  sent once and read from the provider's cache afterwards. When there is more, a line says how many
  entries are not listed.
- After the conversation, at most **1 KiB**: only the rules that were added, changed or removed
  since the chat started, one by one. A rule another chat saves reaches a running chat this way.
  Until this release one changed entry sent the whole memory again, uncached, on every request of
  every running chat, and a deleted entry never reached a running chat at all.
- In the conversation itself, once: the notes delivered as above.

A note nobody confirmed or was reminded of for 90 days is no longer listed at the start of a chat.
It stays in memory and is still delivered when it matches.

## Saving and approval

The agent saves with `set_memory`, which now takes a `scope` (`project` or `global`) and a `type`
(`rule` or `note`), and removes with `delete_memory`.

| The save | Asks you first |
|---|---|
| To memory for every chat | Always, in Bypass permissions too |
| To a project's memory | No. The chat shows a line with **Undo** |
| To a project's memory, from a folder that names another project's remote, when the memory already has entries and this folder was never confirmed | Yes. The card names the project and the paths it is shared with |
| To a project's memory, in a turn that read a web page, an MCP server's answer, the screen or a delegated task's result since your last message | Yes |
| A note the app learned by itself | No. The chat shows a line with **Undo** |
| A note the app curated from what a turn taught | No, unless that turn read something from outside the project: then it waits under **Waiting for you** |
| Any save that needs your answer while a goal is running | It waits under **Waiting for you** in Settings, and the run goes on |

A folder that names another project's remote reads that memory, as before, but writing it needs one
answer from you: a copied folder with its own `.git` config, or a `.git` file that points elsewhere,
could otherwise write another project's rules unseen. Approving the card confirms the folder, and its
next saves ask nothing. The list of confirmed paths is in the project's `project.json`; a memory
written by an older version takes its recorded paths as confirmed. A memory that no folder has been
confirmed for and that has no entries yet is nobody's shared memory, so the first folder that writes
it is taken as its own; once a folder is confirmed, another folder asks even after every entry was
removed.

A project's own rule files (`AGENTS.md`, `CLAUDE.md`) are already read from the project without a
card, so a project rule saved by the agent adds no new authority. Memory for every chat reaches
every project, which is why it always asks. Memory can never grant an approval, skip one, or widen
what a tool may do.

A delegated task reads the rules, is reminded of a note when its own command fails, and has no tools
for memory; no note is learned from what a delegated task ran. A console run (`aib`) reads and writes
no memory, as before.

## Settings › Memory

- **Waiting for you**, first while there is any: saves that needed your answer while nobody was
  there, and notes made of a turn that read something from outside, with Approve and Discard.
- The list **for every chat**, as before.
- **Projects**: each project that has memory, with its entries. You can add a rule, change an
  entry's text, and delete one. Deleting moves the file to the project's archive; **Delete archive**
  is the one action that removes memory files for good. A note that names files lists them under its
  text.
- **How memory works**, last: **Save notes automatically**, **Let the side model word them**,
  **Learn from corrections and struggles**, and the size of what a chat carries at its start. The
  language of the notes the app writes is on Appearance, linked at the foot of the page
  ([Turkish unless changed](../245-language_of_automatic_texts/en.md)).
- **Marks** on an entry that may need a look, each with why in its tooltip: **Gone** (every folder
  and file it names no longer exists in any place the project was seen at), **Unused** (never
  delivered to a chat or listed in front of one, and older than 30 days), **Like another** (its
  vector is nearly the same as another entry's, which is named) and **Not helpful** (marked so in a
  chat, or its command failed again three times and never passed, with **Helpful again** beside a
  mark you made). A project with marked entries has a **Needs a look** button that
  lists only those. The marks change nothing: the app never deletes or merges an entry by itself.

## Where it is kept

```
~/.ai-bridge/memory/
  projects/<folder id>/project.json    the folder's name, the paths it was seen at, and the paths
                                       confirmed to write it
  projects/<folder id>/<name>.md       one entry
  projects/<folder id>/archive/        entries a newer one replaced, or that were removed
  projects/<folder id>/uses.json       how often an entry was delivered or listed in front of a
                                       chat, and how its command went when it ran again
  projects/<folder id>/topics.json     one vector for each entry's summary, and the model that made
                                       it; no text. Made again when missing
  pending/<id>.json                    a save that waits for you
```

An entry is a Markdown file you can read and edit: a few lines of frontmatter (`type`, `summary`,
and for a note the `trigger` error line, the `command`, the `paths` and the `files` it is about, and
`notHelpfulAt` once you marked it not helpful) and a body with
the detail, which is for you and is never sent to a model. A file with no frontmatter is a rule whose
first line is the rule. A file the app cannot read leaves out that one entry and is named in
Settings with the reason; it never turns memory off. Lines the app does not know are kept.

Memory for every chat stays in `~/.ai-bridge/native-memory.json`, which also keeps the switches
(`capture`, `refine`, `promptBytes`). A project folder is never read for memory, and nothing is
written to `~/.claude`.

## Limits of this release

- Delivery by meaning needs an embedding model on the chat's profile, and a delegated task is not
  reminded by meaning.
- A correction is found by its words. A correction that uses none of them (a plain "use X") is
  curated only when the agent saves it with `set_memory`, which it is told to do when you correct
  how it works, or when you ask.
- Undo covers a save. A removal by the agent is not undone from the chat; the file is in the
  project's archive.
- Notes are merged only by curation's replace, and a note is not promoted to a rule or to memory for
  every chat by the app.
- A delegated task that works in its own worktree is not reminded by folder, only by a failed command
  or by what its task text names.
- There is no `/remember` command yet: ask the agent to remember something, or add the rule in
  Settings.
