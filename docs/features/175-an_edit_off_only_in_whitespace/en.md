# An edit off only in whitespace still lands

The built-in agent edits a file by naming the text to replace. Until now that text had to match the file to the last space. A model that dropped the trailing spaces of a line, or wrote a block with the indentation it would use rather than the file's, got "old_string was not found", spent a request reading the file again, and often missed the same way. Now the app takes a second look before it refuses.

## What changes

When the exact text is nowhere in the file, the app looks for it line by line:

1. **Ignoring whitespace at the ends of lines.** `fn a() {` finds `fn a() {   `.
2. **Ignoring indentation.** A method copied as if it stood at the top level finds the same method inside its class. The indentation must differ by the same amount on every line, and that amount is then added to, or taken from, every line of the replacement, so the new lines sit where the file's lines sit. That is what keeps Python and YAML correct.

The block must be found at **exactly one place**. If it could be two places, the edit is refused as before, with the line numbers.

## What you see

The approval card shows the change that will really be made, the replacement already indented as the file is. Nothing is written until you approve it, as with any edit.

## What the agent reads

After the usual "Wrote 43 bytes to …", one more sentence:

> old_string did not match exactly; it matched lines 2 to 3 of the file ignoring indentation: the file's lines are indented 4 space(s) more than old_string, so new_string was indented that much more. Read those lines if the result is not what you meant.

When the [syntax check](../174-syntax_check_after_an_edit/en.md) has something to say, its note follows.

## What is never guessed

- A piece of a line still has to match exactly. Only whole lines are compared loosely.
- Quotes, dashes and other characters are not swapped for look-alikes. Only spaces and tabs are set aside.
- `replace_all` still matches exactly.
- A secret file (`.env` and the like) still matches exactly, and its errors still say nothing about its text.
- When the replacement is already in the file, the agent is told the change looks made already, as before, and nothing is applied twice.
- A block of more than 400 lines, or one that is only blank lines, is not looked for.

It covers `edit_file` and every edit of `apply_patch`, in subagents too, and needs no setting.

## Where it lives

`native/tools/edit_match.rs`, called from `files::prepare` and `PreparedFile::replace_next` when the exact match finds nothing. The result's `looseMatch.notes` is kept in the journal as it was, and the model reads the notes as sentences.
