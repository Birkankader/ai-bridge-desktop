# Live command output and cleaner tool results

## You can watch a command

A command the built-in agent runs now shows its output while it runs, and its card stays open until it ends well. A finished command shows stdout, stderr and the exit code in separate panes. A background process has a **Show output** button, and its saved output stays readable after a restart.

## The model gets less noise

- **Command output** reaches the model as the first 5 KiB and the last 10 KiB of each stream, with terminal codes removed and a marker naming the complete saved file. Your saved output keeps every byte.
- **Tool results** reach the model as plain text instead of JSON inside JSON, which leaves more of the context window for your code. The journal keeps the originals.
- **A background process that ended** is told to the model once, on its next request. An idle chat is not woken for it.
- **Web pages** from `web_fetch` arrive as readable text with links, headings, lists, code and tables. Scripts, styles and anything hidden in the page's own markup are dropped. An element hidden only by a stylesheet class cannot be detected.

## Reads and edits explain themselves

- `read_file` returns numbered lines and pages by line at any file size, and says which line to continue from.
- A failed edit says why: the old text is empty, it matched several times (with the line numbers), or it was not found (with the closest lines, or a note that the new text is already there). None of these asks you for approval first.
- `replace_all` changes every match after one approval.
- A missing path is answered with names close to it, inside your folders only.
- `search_files` groups its results by file and says what it skipped. It finds `a|b` without being told the query is an expression, can list only the matching files or a count per file, pages long results with an offset, and skips binary files such as `.dll` or `.jar` without opening them.
- A small mistake in a call, such as a number sent as text, is corrected before the call runs. A correction never adds authority.

## Secret files ask first

Reading a file such as `.env`, `*.pem`, `*.key`, `*.pfx`, `*.p12`, `id_rsa`, `.npmrc`, `.netrc`, `.git-credentials`, `.pypirc`, `credentials.json`, `.docker/config.json` or `.kube/config` shows an approval card with the file's name, in plan mode too, and `search_files` skips these files. With nobody there to answer, the read is declined and the chat goes on. Commands are not covered by this card. `git_diff` names a changed file of this kind (`.env.production`, say) in its result and shows a note in place of its lines, so what the file holds reaches the model only through `read_file` and its card.
