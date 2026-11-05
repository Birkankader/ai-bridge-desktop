# Documents as attachments

On the built-in agent, **Attach files** in the composer takes Word, Excel and OpenDocument files as
well as text files and [PDFs](../150-pdf_reading/en.md): `.docx`, `.xlsx`, `.odt` and `.ods`. The
message carries the document's text, the way it carries a text file, so it works on any model and
any gateway. The agent can also read the same files itself: `read_file` on a document returns its
text, paged by line.

Last updated 2026-11-05.

## What the agent gets

The chip and the transcript show the document's own name. The model receives the text inside the
usual `<file path="…">` block. Only the text is sent and kept: the chat's `files/` folder holds the
extracted text, not a copy of the document.

| Format | The text |
|--------|----------|
| **DOCX** (Word) | Paragraphs in body order. A tab is a tab and a line break is a line break. A table is one line per row, its cells separated by a tab (several paragraphs in one cell are joined by a space) |
| **ODT** (OpenDocument text) | Headings and paragraphs in order, with the same rules for tabs, spaces, breaks and tables |
| **XLSX** (Excel) | Each sheet, in the workbook's order, under a `## Sheet: name` line, then its rows as lines of cells separated by a tab. Empty trailing cells and empty rows are left out |
| **ODS** (OpenDocument spreadsheet) | The same layout. Content repeated across many columns or rows is expanded up to 256 columns and 10,000 rows per sheet |

## How a file is recognised

By its content, not its name: a zip that holds the parts of the format (`word/document.xml`,
`xl/workbook.xml`, or an OpenDocument `mimetype` of text or spreadsheet). A text file that happens to
be called `notes.docx` is still attached as a text file; a zip that is none of these formats is
refused as a binary file.

## What is not read

- **Formulas are not calculated.** A cell reads as the value the file stored the last time it was
  saved. Dates stay the serial number the file stores, and styling and number formats are ignored.
- **Headers, footers, footnotes and comments** are not read. Of tracked changes, deleted text is
  skipped and inserted text is read.
- **Images, charts and drawing text** are not read; there is no OCR.
- **Merged cells** read as the one cell that holds the value.
- **`.doc`, `.xls`, `.ppt`, `.pptx`, `.rtf` and `.epub`** are not supported. They are refused as binary
  files; save them as DOCX, XLSX or ODT/ODS first.
- **Password-protected files** cannot be read. An Office password protects the whole file, so it is
  refused as a binary file; save a copy without the password. A zip whose parts are encrypted says that
  the document is protected by a password.

## Limits

- A document of at most 32 MiB is read, and reading may take at most 30 seconds. Stopping the turn
  stops it when the agent reads the document with `read_file`. A send spends at most 20 seconds in all
  on the documents it attaches, on a thread of its own, before it is acknowledged, so the window never
  waits past its own 30-second limit: a document not read in that time is let through, read when the
  turn starts (the reading goes on meanwhile and is kept, so it is usually done), and refused there,
  on the turn, if it turns out to be unreadable.
- A document may hold at most 10,000 parts and unpack to at most 128 MiB (one part at most 64 MiB), so
  a file made to unpack into gigabytes is refused with a note that it is too large.
- As for any text attachment, the text that is attached is limited to 256 KiB, and a message to
  1 MiB. For a larger document the send is refused with a note; put the file in the project folder and
  ask the agent to read it with `read_file` (which reads inside the project only), or attach less. `read_file` reads at most 8 MiB of text from one document and says when it
  cut the rest.
- The text of the last sixteen documents read (at most 32 MiB of text) is kept in memory, so paging
  through one document does not read it again. Nothing is written to disk.
- Only the directory of a zip is parsed before its parts are counted: a file that states more than
  65,534 parts, a zip64 directory or a directory over 16 MiB is not taken for a document and is refused
  as a binary file; between 10,000 and 65,534 parts it is a document that is too large.

A file that cannot be read is named with the reason (no text, damaged, too large, too slow), and the
send is refused before anything goes to the model; the chat stays usable for the next message.

Claude Code chats read these files with Claude Code's own tools; this page is about the built-in agent.
