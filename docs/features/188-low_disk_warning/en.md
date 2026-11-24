# A warning before the disk fills up

A built-in chat keeps everything it did in its journal, and a chat that runs for days can make that journal large. When the disk refuses a write, nothing is lost: the records wait in memory and the journal line above the composer says so. Until now nothing said anything before that moment.

## What it does

While a built-in chat's turn or summary runs, the app looks at the free space of the disk that holds the chat (under `~/.ai-bridge`) every 30 seconds. When less than **1 GiB** is free, the journal line above the composer says how much is free and how large the chat's journal is so far, and asks for some space to be freed.

- The line goes away when the space comes back or the work ends; it is shown again at the next turn while the disk is still nearly full.
- When the disk does refuse a write, that line takes its place, as before.
- Nothing is cut, moved or deleted. The journal is the chat's record, and what to free on the disk is the user's choice.

## What it does not do

There is no per-chat size page, no limit on a journal and no archive of the records before a summary: a summary never removes records from the journal, and the chat's history stays whole.

## Where this lives

`files::free_space` in `desktop/crates/ai-bridge-core/src/files/space.rs`, checked by the journal watch in `desktop/crates/ai-bridge-core/src/native/mod.rs` (`JournalWatch`), which sends `NATIVE_JOURNAL_STATUS` with `lowSpace`, `freeBytes` and `journalBytes`; the line is `webview/src/pages/ChatPage/JournalStatusLine.tsx`. See [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md), the recovery table.
