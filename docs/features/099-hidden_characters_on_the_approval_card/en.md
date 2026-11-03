# Hidden characters on the approval card

A command or a path can contain characters you cannot see: controls that reorder text on screen, or zero-width characters. Text like that can look harmless on the card while something else runs.

The approval card now checks what it shows you. When it finds such a character:

- It shows a warning above the options, naming the characters found.
- It draws each one as a visible escape, such as `‮`, in place, so what you read is what runs.
- It does not offer a command prefix rule for that command, so the text cannot become a rule you trust later.

## What is checked

Commands, file paths, URLs, search queries, MCP tool arguments and git commit messages on the card. The characters are the bidirectional controls (U+202A to U+202E, U+2066 to U+2069) and the zero-width characters (U+200B to U+200D, U+FEFF).

## What to keep in mind

The contents of a file edit are not part of this check. A byte order mark or an emoji joined by a zero-width character is ordinary there, and you review an edit as a diff.

The warning does not block anything. The decision stays yours.
