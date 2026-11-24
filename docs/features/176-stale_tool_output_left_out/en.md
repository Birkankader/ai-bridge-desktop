# Stale tool output leaves the agent's context

A long turn of the built-in agent reads a file, edits it, and reads it again. It runs the tests, fixes something, and runs them again. Until now every earlier copy stayed in what the agent was sent with each request until a summary replaced it, and a copy of a file from before an edit is text the agent should no longer believe. Now those copies leave the context, in a way that keeps the provider's cache.

## What is left out

A tool result is out of date when what came after it says so:

- **The same call was made again.** The same tool with the same arguments (in any order) was called later and answered. The newer result stays; the older one goes. This covers a file read twice, the same `cargo test` run twice, the same diff asked for again.
- **A file was written after it was read.** A `read_file` of a file that `write_file`, `edit_file` or `apply_patch` changed afterwards is the old text.

In its place the agent reads a short note, for example:

> [Left out to keep the context small: C:\work\app\src\lib.rs was written after this read, so this text is out of date. Read the file again for its current text.]

## Why it happens in steps

Providers cache the start of a request that repeats the request before. Every result that turns into a note changes the history from that place on, so leaving results out one at a time would throw the cache away again and again. Stale results therefore wait until together they are worth it: at least 64 KiB, and a fifth of all the text the results take. Then all of them go at once, and the history only grows again until the next step.

## What is never left out

- An error, and any call whose later repeat failed: the agent keeps what it last saw work.
- A result under 1 KiB: the note would not be shorter.
- A result with screenshots.
- Anything about files a command changed: the app does not guess what a command did.

## What stays the same

- The journal keeps every result whole, and the chat shows every result as before. Only what the model is sent changes.
- The text a summary is checked against is not touched, so existing summaries stay valid.
- It needs no setting. Fewer old copies in each request also means the automatic summary at 75% of the window comes later.

## Where it lives

`native/compaction/stale.rs`, used by the provider view of a chat turn (`compaction/context.rs`); see "Stale tool output" in [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md).
