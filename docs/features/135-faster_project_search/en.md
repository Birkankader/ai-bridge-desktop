# Project search that finds what the agent asked for

The built-in agent finds code with `search_files`, and in a real chat that tool was costing it turns. Of 31 searches in
one bug-fix chat, 9 came back with nothing to show: 6 asked for `GL_LIGHT0|glLightfv|GL_LIGHTING` without saying the
query was an expression, so the tool looked for that exact text with the bars in it, and 3 asked for more than five
lines of context and got an error instead of an answer. A search over a source folder with a bundled JDK took 34 and 25
seconds, because every `.dll`, `.jmod` and `.jar` in it was opened and read before being put aside as binary.

## What changes

- **`a|b` finds either.** The query is a regular expression unless the agent says otherwise. When it does not say, a
  line holding the query as exact text matches too, so `arr[0]`, `$x` or `map.get(` still find themselves. `regex:
  false` asks for exact text alone, and when such a search finds nothing and the text holds a `|`, the result says that
  `|` separates alternatives only in an expression.
- **Too much context is shortened, not refused.** Up to ten lines around each match; a larger number shows ten with a
  note.
- **Only the files, or a count.** `output_mode: files_with_matches` lists the paths that match and `count` gives the
  matching lines per file, so a broad question ("where is this used?") does not fill the agent's context with lines it
  will not read.
- **Pages.** `limit` (1 to 500) and `offset` page through long results; a full page says which offset comes next. A
  page saved to a file because it is long still names that file.
- **Binary files are not opened.** A name only binary formats use is counted as binary without being read: programs
  and libraries (`.dll`, `.exe`, `.so`, `.jar`, `.class`, `.jmod`), archives, images, fonts, sound and video,
  documents and databases, and GIS rasters and vectors (`.tif`, `.ecw`, `.jp2`, `.shp`, `.dbf`, `.gpkg`, DTED). A file
  over 2 MiB is read only far enough to tell binary from text, so a large binary is no longer listed as a text file too
  large to search.
- **Files that are not UTF-8 are searched.** A Java file with a comment in Windows-1254 used to be skipped as
  unreadable, so its code could not be found at all. It is now searched, with the characters that are not UTF-8 shown
  as `�`, and the result says how many such files there were.
- **Several threads, same order.** The walk and the search run on up to eight threads, in ordered batches, so the
  result is in path order exactly as before. A file is searched once as a whole and line by line only where that found
  something.

## How much faster

Measured on Windows 11 with a release build, the same searches run by the old and the new code one after the other,
four times each; both found the same matches every time.

| Folder | Search | Before | Now |
|------|------|------|------|
| This repository | `MessageType` (stops at 500 matches) | 0.4–0.6 s | 0.1–0.2 s |
| This repository | `GL_LIGHT0\|glLightfv\|GL_LIGHTING` | 2.1–5.5 s | 0.8–1.1 s |
| This repository | `fn lone_carriage_return` | 3.7–5.4 s | 0.6–0.8 s |
| IntelliJ IDEA install (4.3 GB, bundled JDK, no `.gitignore`) | `User Defined 3D Models` | 5.3–5.9 s | 0.5–0.6 s |
| IntelliJ IDEA install | `idea.max.intellisense.filesize` | 4.9–5.4 s | 0.4–0.5 s |

In the IntelliJ IDEA folder the old search named 311 files as text too large to search; the new one names 6 and
counts the others among the binary files it skipped.

## What stays the same

`.gitignore`, `.ignore` and git's global excludes are honoured, `.git` and links are never followed, secret files such
as `.env` are not opened, a file over 2 MiB of text is named so the agent can read it with `read_file`, and the
search stops at 128 MiB read, with a note saying how to narrow it. The walk now stops at 100,000 entries instead of
10,000.

## Where it is

`search_files` of the built-in agent (`desktop/crates/ai-bridge-core/src/native/tools/search_files.rs`). The other
agents (Claude Code, OpenCode) use their own search tools and are not changed.
