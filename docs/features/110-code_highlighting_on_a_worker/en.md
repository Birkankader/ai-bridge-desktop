# Code highlighting off the main thread

A large code block no longer freezes the window while it is coloured, and blocks up to 128 KiB (lines up to 16 KiB) are now coloured instead of shown plain. The earlier limit was 16 KiB.

## What you see

- A finished code block appears as plain text and takes its colours a moment later. A block already coloured keeps them when it is drawn again, for example when you scroll back to it.
- A block above the limit stays plain text. Copy and Wrap work on every byte of it.
- The file viewer in the file panel and the read-only diff cards (the review, the Git panel, checkpoints and the approval card) colour the same way.

## When a worker cannot help

Colouring runs on up to two background workers. Nothing depends on them:

| What happens | What you get |
|------|------|
| A worker cannot start or dies | That block is coloured on the main thread if it is within the old 16 KiB limit, otherwise it stays plain |
| A worker takes more than 20 seconds on one block | That worker is ended and the block stays plain. It is not retried on the main thread, where it could freeze the window |
| Two failures in a row | This window stops asking and colours on the main thread, as it did before |

A worker idle for two minutes is ended, which gives its memory back. The next block starts one again.

## What stays on the main thread

The editable diff (the review window and the review sheet's edit mode, with its per-change accept and reject) is drawn by `@pierre/diffs`, whose edit session suspends that library's worker pool. It keeps its main-thread path. No read-only diff uses that renderer: they are the app's own diff cards, which colour through the workers above, so the library's pool is not loaded at all.
