# Searching a project by meaning

The built-in agent can now find code by what it does, when it does not know what the code is called. A new tool,
**`search_code`**, takes a question in words (`where are user defined 3D models loaded from disk`, `retry of a failed
upload`) and answers with the pieces of the project's source that are most like it: their file, their lines, the
definitions they are in, and for the first few the source itself.

It is the tool for the first question in an unfamiliar codebase. The tools that came before need a word to look for:
`find_definitions` a name (or the words of a name), `search_files` text that is really in a file. A question like
"where is the map redrawn after a layer changes" has neither, and the agent used to guess names and read files until
one fitted.

The tool is **off until a profile names an embedding model**. Nothing is sent anywhere before that. A new provider
profile starts with `EmbeddingGemma-2`, the company gateway's model; a profile you already had keeps what it named.

## Turning it on

Settings › Agents & models › AI Bridge › Helper models › **Embedding model**. Type the model's exact ID or pick it from the provider's
list with Refresh, for example `Qwen3-Embedding-8B` or `EmbeddingGemma-2`. The field belongs to the provider profile,
like the model and the side model: the embedding requests go to the same server as the chat's own requests
(`…/v1/embeddings` beside `…/v1/chat/completions`), with the same key and the same custom headers.

An empty field turns the tool off again.

## What happens then

- **An index is built per project folder.** When a chat in a project starts a turn, the app walks the folder, cuts
  each source file into pieces of at most 60 lines (a piece ends where a method or a class begins, so a method and the
  comment above it stay together), and asks the embedding model for a vector of each piece. This runs beside the
  turn and never holds it. Since 2026-11-25 the pass also starts before the first message: when a new built-in chat
  in a project gets its composer, and when a built-in chat of a project is opened, so the index is usually ready by
  the time the agent searches. A pass starts at most once a minute a folder.
- **The index is kept on this computer**, under `~/.ai-bridge/code-index/`. It holds vectors, file paths, line
  numbers, the names of definitions and, since 2026-11-25, the words of each piece as numbers (a 32-bit hash of each
  word and how often the piece holds it). It does not hold source text.
- **Later passes are small.** Only files whose size or modification time changed are read again, and only pieces
  whose text is new are sent. A second clone or a Git work tree of the same repository shares the vectors, so it
  costs only what differs.
- **A search does not wait long.** It gives the index 20 seconds from the start of the pass to be up to date, then
  answers from what it holds. While a large project is still being indexed a search waits one second, the result
  says so (`1,240 of 9,800 source files are in it`) and the agent is told to use the other search tools meanwhile.
- **A failure costs little.** When the embedding server refuses a request or cannot be reached, the pass stops, keeps
  the files it had finished and is tried again after 30 seconds; the search says why its answer may be incomplete. A
  refused question is an error the agent reads at once.

## What the agent sees

```
1. D:\work\acme-j\src\map\TileCache.java lines 1-14 (defines TileCache, evictOldest)
1: package map;
2:
3: /** Keeps decoded map tiles in memory. */
4: class TileCache {
…
8:     void evictOldest(int budget) {
…

2. D:\work\acme-j\src\net\Upload.java lines 1-14 (defines Upload, sendWithRetry)
…
These are the pieces most like the question, not proof that they answer it; a piece's lines are as they were when the
index last read the file.
```

- `path` narrows a search to a folder or one file, `glob` to files (`*.java`), and `limit` sets how many pieces are
  listed (8 unless set, 30 at most).
- One result shows at most 240 lines of source. A piece beyond that is listed with its lines, to be read with
  `read_file`.
- Pieces whose path or definition names hold the question's words are mixed into the ranking, so a question that
  half-remembers a name (`send with retry`) also finds it.
- **Words in the code count too** (new on 2026-11-25). Pieces whose text holds the question's words are a third
  ranking (BM25, as search engines rank pages: a word few pieces hold counts more than a common one, and a long piece
  is not favoured for being long). A question that names what is really written in the code (`attempts backoff`,
  `LinkedHashMap eviction`) finds it even when the embedding model ranks it lower. An identifier is read as its parts,
  so `sendWithRetry` holds `send`, `with` and `retry`. An index built before this gets the words at its next pass:
  the files are read and cut again, nothing is sent to the embedding model again.
- In the chat the call is one line, like the other searches: **Searched** *where tiles are evicted* · *8 results*.

## What is sent, and what is not

- The files the agent's own file tools would read: `.gitignore`, `.ignore` and Git's global excludes are honoured,
  links are not followed, and files whose names mark them as secret (`.env`, key files, credentials) are never sent.
- Source files only: the languages the symbol tools read (Java, Rust, Python, JavaScript, TypeScript, TSX, Go, C,
  C++, C#), a list of other code file types (Kotlin, Swift, Ruby, PHP, SQL, shell scripts, CSS and more), and
  Markdown. Not JSON, YAML, XML or HTML.
- Not files over 512 KiB, and not generated or minified files (lines of 400 characters on average).
- Each piece goes with its path and the names of the definitions around it written above it. That is most of what
  tells two similar pieces apart.
- Only to the provider of the chat's own profile. There is no other service, and no approval card: it is the same
  server the chat already sends the files it reads to. The difference is that an index sends every source file of
  the project, not only the ones the agent opens, which is why the tool stays off until you name a model.

## Deleting an index

The same row in Settings shows what the indexes hold on this computer (`Search indexes on this computer: 3, 41.5 MB`)
with a **Delete indexes** button. Deleting loses nothing but time: a chat's next search builds its project's index
again.

An index is also started again by itself when the profile's embedding model or endpoint changes, because vectors of
two models cannot be compared.

## Good to know

- **Which model?** Any model the provider serves on the OpenAI embeddings API. Questions and pieces are written the
  way the model's family expects (Qwen3-Embedding's `Instruct:` / `Query:` lines, EmbeddingGemma's `task: … | query:`
  and `title: … | text:`); another model gets the plain text.
- **How large is an index?** A vector is kept as at most 1,024 numbers of one byte each, about 1 KiB a piece. A
  project of 10,000 source files is some tens of megabytes. One folder's index stops at 200,000 pieces and says so.
- **How long does the first index take?** That depends on the embedding server. The app sends two requests of 16
  pieces at a time, so a large model on a busy server may need many minutes for a large project. It goes on in the
  background across turns, keeps what it has done when the app closes, and continues from there.
- **A match is a likeness.** The agent is told to read the code before relying on it, and the result says the same.
- **Plan mode and delegated tasks** have the tool too: it only reads. A task that runs in its own work tree reads the
  vectors of the folder it was copied from and embeds only what it changed.
- **Two AI Bridge processes** (the app and `aib`) can search one project at once. One of them adds to the index; the
  other reads what is there and says so.
- **The other agents** (Claude Code, OpenCode, DeepSeek) are not affected: this is a tool of the built-in agent.

## Not measured yet

How much better the agent finds things with this tool has not been measured on a real project, and neither has either
of the two embedding models named above. The numbers the app uses (60 lines a piece, 1,024 numbers a vector, the
weight of name matches and of word matches) are starting values.
