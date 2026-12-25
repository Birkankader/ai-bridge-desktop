# The built-in agent can look through your earlier chats

"How did we fix the tile cache last month?" The answer is in an earlier chat, and memory keeps only
what was saved. The built-in agent now has a tool for that: `search_chats` searches the project's
other chats with it and brings back the turns that match, with what you asked and what was answered.

Last updated 2026-11-25.

## What it does

When the agent decides an earlier chat may know something, it calls `search_chats` with a few words
or a sentence. The app reads the built-in agent's other chats of the same project folder and ranks
each turn (one message of yours and the answers to it) two ways:

- **By words.** The turns that hold more of the query's words come first, and a word that few turns
  hold counts more than a common one (BM25, as search engines rank pages).
- **By meaning**, when the chat's profile has an embedding model (Settings › Agents & models ›
  Advanced › **Embedding model**, the same one search by meaning in code uses). A Turkish question can find a turn
  written in English.

The two orders are joined into one, and the best five turns come back (the agent can ask for up to
ten). Each one names its chat, the chat's title, its date, whether it matched by words, by meaning or
both, and an excerpt of at most 800 characters: the start of what you asked, and the part of the
answer around the words of the query.

The chat shows the call as one row, **Searched** and the query, with how many turns came back.

## What it reads, and what it leaves out

- Only chats with the built-in agent in the same folder. A chat of another folder and a Claude Code
  chat are not read; a chat without a project reads the other chats without a project.
- Not the chat that is asking, and not the chats of delegated tasks: their work came back to their
  parent already.
- A turn you took back with **Regenerate** or **Edit and resend** is left out.
- The 300 most recently used chats at most, the last 16 MiB of each chat's journal, 128 MiB in all,
  and five seconds of reading. When a limit is reached the result says how many chats were not read,
  and the agent is told.

It only reads. Nothing in a chat is changed, and the tool asks for no approval, in plan mode too.

## Memory treats what it found as outside content

An old chat may quote a web page or an MCP server. So a turn that called `search_chats` counts as
having read something from outside the project: a project memory save later in that turn shows its
card, and a note the app curates from that turn waits under **Waiting for you** in Settings › Memory.
The tool's description also tells the agent that an old chat may be outdated and should be checked.

## What it costs and where it is kept

Searching by words costs nothing beyond reading the journals. Searching by meaning spends the
gateway's quota: one request for the query each time, and one for each turn that has no vector yet,
at most 64 turns a search (the newest chats first; the rest are made at the next searches). A turn is
embedded only once.

The vectors are kept in `~/.ai-bridge/chat-index/<project>/<chat>.json`: per turn, the vector and a
hash of the text it was made from, never the text. A turn whose text changed is embedded again, a
file made by another model or endpoint is not used, and deleting a chat deletes its file. The words
are read from the journals at every search and kept nowhere.

## Limits of this release

- A delegated task does not have the tool. A console run (`aib -p`) has it and reads the app's chats
  of its folder.
- A turn is matched by what you wrote and what the agent answered, not by the tool results in
  between: a command's output is not searched.
- The threshold below which a turn is not counted as alike by meaning (0.35) has not been measured on
  real chats yet.
