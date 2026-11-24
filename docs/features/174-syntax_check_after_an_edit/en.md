# A syntax check after each edit

When the built-in agent edits a file, the app now reads the file it just wrote with a parser for its language. If the edit broke the syntax, such as a brace left open, a stray token or a half-finished statement, the agent learns it in that edit's own result, not three steps later from a build that fails.

## What you see

The edit's row in the chat says so in place of a plain **Applied**:

> Edited src/lib.rs · Applied · 1 new syntax error

A patch over several files adds up the new errors of all its files.

## What the agent reads

After the usual "Wrote 25 bytes to …", one more sentence:

> Syntax check: the Rust parser reads 1 error(s) in the file as written, 0 before this edit: line 2, column 11: unexpected `=`. The edit is saved. Read those lines and fix what is wrong; the parser can be mistaken about macros or syntax newer than its grammar.

It names up to five places, the lines the edit touched first, and says how many more there are.

## How it behaves

- **The edit always stands.** The check never refuses or undoes an edit, and Restore works as before. It only adds a note.
- **Only errors the edit added count.** The file is read before and after the edit. A file that was already broken, or code a parser does not understand, says nothing until the edit makes it worse.
- **Languages:** Java, Rust, Python, JavaScript, TypeScript, TSX, Go, C, C++ and C#, read with the same tree-sitter grammars as the agent's outline and symbol tools. A `.h` header is read as C++. Other files are not checked.
- **Bounded:** a file over 2 MiB is not checked, and a parse that takes longer than 2 seconds is given up. Nothing is run and nothing is written; it needs no setting and has none.
- **After your formatter:** when a [formatter](../118-formatter_after_edits/en.md) is set, the check reads the file as the formatter left it.
- Every way the built-in agent edits a file is covered: `write_file`, `edit_file` and each file of `apply_patch`, in subagents too.

## What to keep in mind

- A parser is not a compiler. It finds syntax only: a wrong type, a missing import or a failing test still shows only when the agent builds or tests. And it can call something an error that your compiler accepts, mostly around C and C++ macros or very new syntax. That is why the note asks the agent to read the lines, not to trust the parser blindly.

## Where it lives

`native/tools/syntax_check.rs`, called from `files::execute` once the file is written, outside the path lock; the result's `syntax` field (`parser`, `errors`, `errorsBefore`, `at`, `note`) is kept in the journal as it was, and the model reads its `note`.
