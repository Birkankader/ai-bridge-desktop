# Reading PDFs on the built-in agent

The built-in agent reads PDFs. It works on any model and any gateway, because the agent does not
send the PDF itself to the model: it takes the text out of the PDF and gives the model that text.

## Asking the agent to read a PDF

Name the file, for example "read `docs/spec.pdf` and list the deadlines". The agent's `read_file`
tool reads a PDF as its text, one page after another, each page under a line such as
`--- Page 3 of 12 ---`. A long PDF is paged like a long text file: the agent reads the first
2,000 lines (or 32 KiB) and asks for the rest when it needs it, so a PDF of hundreds of pages
works too.

A file counts as a PDF by its content (the `%PDF-` header), not its name.

## Attaching a PDF to a message

The paperclip in the composer (**Attach file**, then **File**) takes a PDF as well. The message carries
the PDF's text, as it carries a text file. The chip and the transcript show the PDF's own name.

The text an attachment carries is limited to 256 KiB, as for any text file. For a larger PDF the
send is refused with a note; ask the agent to read the file with `read_file` instead.

## What a PDF can and cannot give

- **Text pages** read as their text, with paragraphs separated by one blank line.
- **Scanned pages** are images with no text layer. They read as `[no text on this page]`, and the
  agent is told which pages those are. There is no OCR. A PDF that has no text at all cannot be
  attached.
- **Password-protected PDFs** cannot be read. A PDF that only restricts printing or copying opens
  normally.
- **Tables and columns** come out as lines of text in reading order, not as a table.
- A page the parser cannot read reads as `[this page could not be read]`, and the other pages
  still read.

## Limits

- A PDF of at most 64 MiB is read.
- Taking the text out of one PDF may take at most 60 seconds, and stopping the turn stops it.
- The text of the last four PDFs read is kept in memory, so paging through one PDF does not read
  it again. Nothing is written to disk.

Claude Code chats read PDFs with Claude Code's own tools; this page is about the built-in agent.
