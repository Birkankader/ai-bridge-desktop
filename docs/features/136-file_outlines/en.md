# File outlines for the built-in agent

The built-in agent can now ask for a file's outline before it reads the file. `list_symbols` lists the classes,
interfaces, enums, records, functions, methods, constructors and properties in one source file, nested as they are in
the file, each with its first and last line and the line that declares it. The agent then reads just the method it
needs instead of paging through the file to find it.

In a real bug-fix chat the agent read a Java class of about 1,900 lines in seven pieces and a test file of about 12,700
lines in four, looking for a method it could have found in one step.

## What the agent sees

```
src/Map.java: Java, 7 lines, 4 definitions
1-7 class Map: public class Map
  2-2 constructor Map: public Map() { }
  3-5 method render: public void render(int x)
  6-6 method draw: void draw() { }
```

- **Ten languages.** Java, Rust, Python, JavaScript (with JSX), TypeScript, TSX, Go, C, C++ and C#. A `.h` header is
  read as C++, which reads C headers too. Other files get a short answer pointing to `read_file` and `search_files`.
- **The declaring line, not the annotation.** A Java method that starts with `@Override` shows its signature line.
- **Narrow it by name.** `name` keeps the definitions whose name contains it, ignoring case, together with the class or
  namespace around each, so a 12,000-line test file can be cut down to the tests it asks about.
- **Broken files still work.** A file with a syntax error keeps every definition the parser could place, and the result
  says that something may be missing.

## What it does not do

- It reads names, not types: it knows a file's shape, not what a name refers to.
- It reads one file at a time. Finding a name across the project is the next step.
- Nothing is indexed or written to disk; the file is parsed when asked, which takes milliseconds for a usual file and
  under two seconds for a generated 6.7 MB header.
- A secret file such as `.env` is refused; `read_file` can still read it after its approval card. A file over 8 MB is
  sent to `read_file`.

It needs no approval and works in plan mode, like `read_file`. In the chat the step reads "Listed src/Map.java", with
the name it was narrowed to and how many definitions it listed.

## Where it is

`list_symbols` of the built-in agent (`desktop/crates/ai-bridge-core/src/native/tools/symbols.rs`, `outline.rs` and
`grammars.rs`), built on [tree-sitter](https://tree-sitter.github.io/tree-sitter/) 0.26 and its grammar crates. The
parse tables add about 14 MB to the app and under 1 MB to the installer. The other agents (Claude Code, OpenCode) use
their own tools and are not changed.
