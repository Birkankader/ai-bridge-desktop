# Search the project from the file panel

The file panel has a search box above the tree. Type and it searches the text of the project's files; clear the box, or press Escape in it, and the tree comes back as it was.

Each result shows the file, the line and the text of that line. A click opens the file in the read-only viewer, scrolled to that line and with the line marked.

## How it searches

- Your text is matched literally by default, ignoring case. The `.*` button makes it a regular expression, and a pattern that does not parse shows the reason.
- Files your `.gitignore` leaves out are not searched, as in the tree.
- A newer query cancels the one still running.

## Where it stops

The search has limits so a large project stays usable, and the panel says when one was reached:

- At most 500 matches.
- At most 5 seconds.
- Files over 512 KiB, the viewer's own limit, are counted as skipped and not read.
