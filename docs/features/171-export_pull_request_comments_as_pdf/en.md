# Export a pull request's comments as a PDF

A pull request's page on the Board (**Jira & PRs** in the session rail) can now save the comments you
choose as one PDF: the comments people wrote on Bitbucket, their replies, and the drafts of the app's
own review. Use it to hand a review to someone who does not open Bitbucket, to attach it to a ticket,
or to keep it.

This builds on [Pull request review](../157-pull_request_review/en.md) and
[Pull request readiness and automatic review](../165-pull_request_readiness_and_automatic_review/en.md).

## How to export

1. Open **Jira & PRs › Pull requests** and click a pull request.
2. Click **⋯** (**More actions**) at the top of its page, then **Export comments**. It is off when
   the pull request has no comments and no review drafts.
3. Every comment is ticked at first. Untick the ones you do not want, or use **Select none** and
   tick only a few; **Select all** ticks them all again. The line beside the buttons says how many
   are chosen.
4. Click **Export as PDF**. The system's save dialog opens on a name such as
   `odeme-PR-42-yorumlar.pdf`; choose where it goes. Cancelling the save dialog leaves the list as it
   was, so you can change the choice and try again.

When the file is saved, a notice says where. A save that fails (a folder you cannot write, say)
keeps the dialog open with the system's reason.

## What the list offers

- **Bitbucket comments**: every comment of the pull request's activity, in the order the
  **Activity** tab shows them, each reply indented under the comment it answers. A reply is its own
  line, so you can export a reply without its thread. A comment on a line of the diff shows its file
  and line.
- **Review drafts**: the drafts of the app's review as this window holds them, with your edits.
  Posted drafts are offered too and say **Posted**, a draft somebody already said on the pull
  request says **Already said on the pull request**; discarded drafts are gone.

Only the comments the page loaded are offered: the activity Bitbucket returned for the pull request
when its page opened.

## What the PDF holds

At the top: the pull request's title, then its project and repository, its number, its branches
(`feature/x into main`), its state, its author, its link, the app's review score when a draft is
exported, and the date and time of the export.

Then a section per kind, **Bitbucket comments** and **Review drafts**, each with the number
exported. For every comment:

- who wrote it (a draft says **AI Bridge review**, with the agent's name when one wrote it),
- when (a draft carries the time of the review),
- the file and line, when it was written on one (a draft on the whole pull request says so),
- for a draft, its severity (**bug**, **risk**, **small thing**, **unused code**, or the reviewer's own
  word), and whether it was posted or already said by someone on the pull request,
- the text, as written: Markdown stays Markdown, line breaks stay.

Pages are A4 with a page number at the foot ("Page 2 of 3"). The PDF's own words follow the app's
language, so a Turkish app writes "Sayfa 2 / 3", "Dallar", "Ciddiyet". The text is real text: it can
be selected, copied and searched.

## Turkish letters and fonts

The app writes the PDF with a font of your computer and embeds only the letters the PDF uses, so the
file stays small (tens of kilobytes) and shows the same on every PDF viewer. On Windows that is
Segoe UI (else Arial, else Tahoma); on Linux DejaVu Sans, Liberation Sans or Noto Sans; on macOS
Arial. Every Turkish letter (ç ğ ı İ ö ş ü and their capitals) is in all of them, and so are most
other scripts' letters and signs such as arrows.

If none of these fonts is found, or its licence does not allow embedding, the app falls back to
Helvetica, which every PDF viewer has. Turkish letters still come out right; a sign outside
Western European and Turkish letters (an arrow, an emoji) is written as `?`.

A character the embedded font has no glyph for (an emoji, usually) is drawn as the font's empty box.

## What it does not do

- Nothing is sent anywhere. The PDF is made on this computer from what the page shows; Bitbucket is
  not asked again and no comment is posted.
- From a phone or another paired device **Export comments** is not shown, and the request is refused:
  the save dialog would open on the computer running AI Bridge, where nobody sees it.
- Pictures and attachments in comments are not exported; their Markdown text is.

## For developers

- The webview builds the document (`webview/src/pages/BoardPage/commentExport.ts`), every word
  already in the user's language, and sends `EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS` with
  `{ fileName, document }`. The dialog is `ExportCommentsDialog.tsx`.
- The core (`handlers/atlassian_work.rs`, `export_pull_request_comments`) asks the Host for a save
  path (`Host::pick_save_path`), lays out and writes the PDF (`ai-bridge-core/src/pdf/`) off the async
  runtime, and answers `saved`, `cancelled` or `error`. The message is on the paired-device refusal
  list (`remote.rs`, `dialog`).
- No PDF crate is used. The writer is a few hundred lines of objects and streams; the font is a
  TrueType subset (the drawn glyphs, renumbered, composite parts included, with `cvt`, `fpgm`, `prep`,
  `OS/2` and a version 3 `post`) embedded as a `CIDFontType2` under `Identity-H` with a `ToUnicode`
  map. Reading the font's tables uses `ttf-parser` 0.25, which was already built into the app through
  `pdf-extract`'s `lopdf`, so the export adds no crate and no version. The Helvetica fallback uses
  `WinAnsiEncoding` with a `/Differences` array that puts Ğ İ Ş ğ ı ş where Windows-1254 has them.
- The desktop save dialog now offers the file type of the name it starts on (PDF for this export,
  JSON for an exported built-in chat, Markdown for an exported chat); it used to offer Markdown for
  every save.
