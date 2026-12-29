# Git writes, web fetch, task results, revert, native search and text attachments

The built-in agent gained the tools it was missing around a change, and the surfaces that make
them safe to use. Nothing here is automatic: every write is still one exact approval, and
everything it writes is still restorable.

## Git, without leaving the app

The agent could already read a repository. It can now make the four small writes a task usually
needs, each with its own exact approval:

- **`git_add`** stages the exact files it lists. The approval names every path; no other path is
  staged. A file that a `.gitattributes` sends through a Git filter is refused by name, because AI
  Bridge does not run filters and would store the wrong bytes; stage it from a terminal.
- **`git_commit`** commits the staged files with exactly the message in the approval. The approval
  also names the author (`user.name` / `user.email`, from the repository first, then the user's own
  Git config) — a commit without an author is refused before approval, with the keys to set.
  Repository hooks do not run (every Git command uses the app's own private, empty hooks folder),
  `--no-verify` is never passed, and commits are explicitly **unsigned** (`--no-gpg-sign`), so a
  repository with `commit.gpgSign=true` cannot start a signing program. No background `gc` or
  `maintenance` process is left behind either.
- **`git_create_branch`** creates one local branch at the current commit without switching to it.
- **`git_switch`** switches to an existing local branch. It refuses while uncommitted changes are
  in the way, and it never creates, forces or resets anything. It also refuses when the target
  branch's tree (or the current one, or `.git/info/attributes`) sets a `filter=` attribute, because
  the checkout would leave the filter's pointer text in place; switch from a terminal then.

Line endings follow your own Git setting (`core.autocrlf`): on Windows a one-line edit shows as one
line in `git_diff`, `git_add` stores the file as your own `git add` would, and `git_switch` writes
files with the line endings you are used to.

There is no push, reset, rebase, force, amend or configuration write. Every command goes through the
same hardened runner the read-only Git tools use: no pager, no repository or global config that
names a program, no hooks, no external diff, no transport. A grant covers exactly one tuple — the
same paths, message, branch, staged set and author. Changing the commit message asks again.

### A folder inside a larger repository

When the folder you opened is part of a larger repository (one package of a monorepo, say), the
Git tools used to refuse with *Git commands are limited to the exact workspace root*. They now work
there, kept to that folder:

- `git_status` lists only the folder's paths, `git_diff` shows only its changes, and `git_log` lists
  only the commits that change it. Paths are named from the folder, and the result tells the agent
  that it is looking at part of a larger repository.
- `git_add` stages the folder's files, and the approval names the repository they go into.
- `git_commit` is refused while a file outside the folder is staged, including the old path of a
  file renamed into it: committing those is yours to do. The staged list on the card now shows both
  sides of a rename.
- `git_switch` is refused, because switching branches rewrites the whole repository, not only the
  folder. Switch from a terminal, or open the repository's root folder as the project.

A folder whose `.git` points at another repository is still refused, as is a folder whose
repository keeps its files somewhere else.

## Fetching one web page

`web_fetch` reads one public `http`/`https` URL after an approval that shows the URL. The card offers
**Allow `example.com` for this chat**, so a documentation page can be read repeatedly without
answering every call.

What it refuses is the point: URLs with credentials, anything that is not `http`/`https`, loopback,
private, link-local, multicast, CGNAT and cloud-metadata addresses (every address the name resolves
to must be public), and non-text content. The connection is pinned to the checked address, so a
resolver that answers differently on a second lookup cannot redirect it; redirects are followed by
hand, at most five, and every hop is checked the same way, while a redirect to another host is
refused: the approval, or the chat's grant, was for the first host, and the model reads the new
address in the error and asks about it on its own. Bodies are bounded to 2 MiB and the fetch
to 20 seconds. What the model sees is wrapped as untrusted web content with its source URL.

Web search is a separate feature now: see [Web search for the built-in agent](../071-web_search/en.md).

## Applying a delegated task's result

A retained child task's **Changes** view now has **Preview apply**. It shows the exact diff against
the parent workspace's files as they are at that moment, and names each conflict per file (the file
changed, already exists, no longer exists, is binary or is too large). **Apply to the project** is
offered only when there is no conflict, and it is one confirmation.

An apply is not a copy: every file is written through the same checkpoint ledger as a native edit,
with a durable intent in the conversation journal, so it appears in the checkpoint list and can be
restored like any other file change. A partial failure says so and leaves the written files
restorable. Commands and MCP effects remain outside that coverage.

## Reverting an edit from the review sheet

The review sheet of a native chat has a **Revert** section. It is offered only while the file still
matches exactly what the edit recorded — if anything changed the file afterwards, it says so and
offers nothing. **Revert the whole file** restores what the file held before the agent's first edit
to it; each change in the diff can also be reverted on its own.

A revert goes through the checkpoint ledger and is recorded in the journal, so it is itself
restorable. Files the agent did not edit are never offered. The section appears in the built-in
agent's chats; a Claude CLI chat has no app-owned checkpoint ledger, so it keeps its read-only view.

## Search inside built-in-agent chats

Conversation search used to read Claude transcripts only, so a built-in-agent chat was findable by
title and nothing else. It now also reads native journals: what you typed, what the model answered,
the tools it called and the paths those calls named. Results open the chat at the matching message.

The scan is bounded (about 120 ms and 8 MiB per page), cancellable, and reads the journals without
changing them. There is no index to rebuild and nothing to delete: if the data were removed, a
search would simply read the journals again.

## Text files in the composer

The paperclip attaches text files to a native chat. Each file is bounded to 256 KiB and a message to
1 MiB, and a binary file is refused with a clear message instead of being mangled. The file travels
with its path and a clear delimiter, so the model knows where the text came from, and the transcript
shows a chip for it. PDFs ([feature 150](../150-pdf_reading/en.md)) and Word, Excel and OpenDocument
files ([feature 147](../147-document_attachments/en.md)) are attached as their text; any other binary
file is still refused.

The journal keeps the stored copy's relative path and SHA-256 (like images), plus the path the file
came from — never the content twice. Images still follow the chat's model setting; text files do
not. The welcome text and the paperclip's tooltip follow that real capability.

## Limits

- Git writes are four tools, one repository at the workspace root; there is no staging of deletions
  outside the listed paths and no interactive rebase.
- A commit runs no repository hook, including a hook the user wanted, and is never signed; the
  approval states both. A file or branch that needs a Git filter is refused with instructions to use
  a terminal rather than writing the wrong bytes.
- `web_fetch` reads text, not images, PDFs, audio or video. It cannot use a proxy, and a host whose
  name mixes public and private answers is refused. Only IPv6 global unicast (2000::/3) is
  eligible, minus Teredo, documentation and 6to4. Plan mode now offers `web_fetch` and `web_search`
  after the same exact approval, because reading the web changes nothing on the machine; every write
  is still refused there.
- Web search is documented separately in [071](../071-web_search/en.md); per-domain grants outside
  the chat and a fetch from a delegated child are not part of this delivery.
- Apply accepts text changes up to 2 MiB per file and 8 MiB per result; a binary change cannot be
  previewed or applied, and a mode-only change is not applied.
- Revert covers recorded native edits only, and only while the file still matches their result.
- Native search scans journals; it does not index message attachments' contents.
