# Finding a name across the project

The built-in agent can now look a name up across the whole project instead of searching text for it and reading every
hit. Three tools answer the questions a developer asks an IDE:

- **`find_definitions`** — where is `render` defined? Each definition with its file, its lines, what it is inside and
  the line that declares it, and how many places use the name.
- **`find_references`** — who uses `render`? Every call, `new`, type and Rust macro use, grouped by file, each with the method it
  is in and the text of its line, after the places that define it.
- **`map_project`** — where is the core of this codebase? The files the rest of the project uses most come first, each
  with its classes, functions and methods.

Before this the agent ran `search_files` for a name, got every comment and string that mentions it, and then read the
files one by one to see which hit was the method it wanted.

## What the agent sees

```
3 definitions of `render` in 3 files (used by name at 3 places in 2 files; find_references lists them):

lib/util.py
  1-2 function render: def render():

src/Panel.java
  2-4 method render in class Panel: public void render(int x)

src/View.java
  2-4 method render in class View: public void render(int x)
```

```
`render` is used at 3 places in 2 files. Uses are matched by name, so a different symbol with the same name is listed too.
Defined at: lib/util.py 1-2 function render; src/Panel.java 2-4 method render in class Panel; src/View.java 2-4 method render in class View

src/App.java
  4 call in method start (2-6): view.render(1);
  5 call in method start (2-6): new Panel().render(2);

src/Panel.java
  3 call in method render (2-4): super.render(x);
```

```
4 source files read under the project; the 4 that other files use most come first. A file counts as used when another file of its language uses a name it defines, matched by name; test code is not counted.

src/View.java (Java, used by 2 files)
  1-6 class View (used by 2)
    2-4 method render
    5-5 method draw
...
```

(Paths are shown in full in the real result.)

- **Qualified names.** `View.render`, `View::render` or `View#render` keeps the definitions inside `View`. When there
  is none, the result lists every `render` and says so.
- **Forgiving names.** A name with no exact match finds the ones that differ only in case, then the ones that contain
  it, and says which it did.
- **The source comes with it.** When `find_definitions` finds at most five definitions, each one is followed by its
  source, numbered as `read_file` numbers lines, up to 300 lines in one result. The agent used to find a method in
  one reply and read it in the next; in the chats we measured each such reply cost 5 to 15 seconds. A definition that
  does not fit is listed without its source, and the result says how to read it.
- **A name written from memory.** When no name is or contains what was asked, `find_definitions` cuts it into words
  (`UserDefined3DModelTest` is user, defined, 3d, model, test) and lists the names that hold every word, in any
  order: it finds `test048UserDefined3DModels`. The words can also be written with spaces (`user defined 3d models`).
  It lists the 30 names with the least beside the words; a word no name holds finds nothing.
- **Pages.** `find_references` lists 100 uses a page (at most 500); a page that is not the last names the offset of the
  next one.
- **The core first.** `map_project` ranks files the way Aider's repository map does: a file that uses a name another
  file of the same language defines points at it, and PageRank over those links puts the files everything leans on
  first. A long, specific name such as `read_session_title` counts for more than `get`; a call through a value such as
  `items.len()`, which is mostly a library's method, counts for little; test files and test modules are never what
  others use. It lists 30 files by default, at most 200, with their top-level definitions and members, the ones other
  files use first.
- **`path` and `glob`** narrow every tool to a folder, a file or a kind of file.

## What it does not do

- It matches names, not types. Two methods called `render` in different classes are one name, and every result says
  so. It is not a language server.
- Nothing is written to disk. Each file is parsed the first time a call needs it and kept in memory with its size and
  modification time, so the next call parses only what changed. The memory it keeps is capped (96 MiB for the whole
  app), and a call that asks for one name parses only the files that contain that name.
- One call reads at most 30,000 source files and 256 MiB; a file over 8 MiB is left out. Each limit comes with a note
  that says how to narrow the call.
- It reads the ten languages `list_symbols` reads: Java, Rust, Python, JavaScript, TypeScript, TSX, Go, C, C++ and C#.

All three need no approval and work in plan mode, like `search_files`. In the chat, `find_definitions` and
`find_references` read "Searched render" with how many they found, and `map_project` reads "Listed ." with how many
files it listed.

## Where it is

`find_definitions`, `find_references` and `map_project` of the built-in agent
(`desktop/crates/ai-bridge-core/src/native/tools/project_symbols.rs`, with the in-memory index in `symbol_index.rs`),
on the same tree-sitter outline as [`list_symbols`](../136-file_outlines/en.md). The other agents (Claude Code,
OpenCode) use their own tools and are not changed.
