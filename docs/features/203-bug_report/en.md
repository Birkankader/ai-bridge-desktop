# Report a bug by mail

A bug button at the foot of the session rail opens a short form. What is filled in there goes by mail
from your own Outlook account to the address the build was made with (`AI_BRIDGE_ORG_BUG_REPORT_TO`,
see "Organization builds" in `AGENTS.md`), with the app's version, the system and, unless left out,
the end of the app's logs. There is nothing to set up: no address to type, no mail server, no
setting. Nothing goes to a ticket system or to the original project. A build made without an
address sends nothing and says so; report the problem on the project's issue tracker instead.

Last updated 2026-11-27.

## What it needs

- **Windows** with **Outlook for Windows (classic)**, the desktop Outlook of Microsoft 365 or Office,
  with your mail account set up in it. The new Outlook (the one from the Microsoft Store) cannot send
  mail for another app, and neither can Outlook on the web.
- Outlook does not have to be open. When it is closed, the app starts it, sends, and waits up to 30
  seconds for the mail to leave the Outbox.

## Sending a report

1. Click the **bug** beside your name at the foot of the rail, or choose **Report a bug** in the
   command palette (Ctrl+K).
2. Fill in **Title** and **What happened?**; **Steps to reproduce** is optional. Pick a **Severity**
   (Low, Medium, High).
3. **Attach files** adds up to five files, 10 MB together. A screenshot on the clipboard can be pasted
   into the form (Ctrl+V) and is added as a file.
4. **Attach the app's logs** is on: the last 256 KiB of `desktop.log` and `webview.log` go with the
   mail. They can hold chat text and file paths; turn it off for a report that must not carry them.
5. **Send**. The form stays open while Outlook takes the mail, then says **Report sent** and names
   the address, or says why it was not sent and keeps everything you typed.

The mail is an ordinary mail of your account: it is sent from your address, a reply comes back to
you, and Outlook keeps it in **Sent Items**. When Outlook was closed and the mail has not left within
30 seconds (Outlook still connecting, or offline), the form says the report is waiting in the
**Outbox**; it goes the next time Outlook is open and connected.

The bug button is not shown on a [paired device](../116-access_from_another_device/en.md): Outlook
on the computer sends the report and can stop there to ask something, where nobody on the phone
would see it.

## What the mail holds

- Subject: `[AI Bridge] Bug report (<severity>): <title>`, in Turkish
  `[AI Bridge] Hata bildirimi (<önem>): <başlık>` when the app is in Turkish.
- From: your Outlook account. To: the build's address (`AI_BRIDGE_ORG_BUG_REPORT_TO`).
- The text: the title, severity, what happened, the steps, then the app's version, the operating
  system, the web view, the page the window was on, the chat and its folder when there was one, and
  when it was sent. Its labels follow the app's language (Turkish or English).
- The attached files, and the two log ends when they were left on.

## When it is not sent

| What the form says | Why |
|---|---|
| Outlook for Windows (classic) is not installed | No Outlook that another program can drive (`80040154`, class not registered): only the new Outlook or none. |
| Outlook did not send the report | Outlook refused or did not answer; its own words follow. Usually no mail account is set up yet (Outlook then shows its setup window on the computer and the send gives up after two and a half minutes), or Outlook asked whether a program may send mail and nobody answered. |
| The report is too large | Over five files or 10 MB of files; attach fewer or leave the logs out. |
| Reports can be sent only on Windows | The app runs on Linux or macOS, where there is no Outlook to drive. |

## How it works

- The window sends `SEND_BUG_REPORT` with the form; the core (`ai-bridge-core::bug_report`) checks
  it, builds the subject and the text, and hands the mail to the `Mailer` of the services. The
  recipient is the constant `bug_report::RECIPIENT`; nothing is read from the settings, so no
  project and no settings file can send a report somewhere else.
- The Outlook mailer (`bug_report/outlook.rs`) writes the mail into a private folder of its own under
  the system temp folder (`ai-bridge-bug-report-<id>`: `mail.json` and one subfolder per attachment,
  with a name Windows takes), then runs Windows PowerShell without a window, with a fixed script
  passed as `-EncodedCommand` and only the folder's path in the environment. The script makes an
  `Outlook.Application` COM object, creates a mail item, sets `To`, `Subject` and `Body`, adds the
  attachments and calls `Send`, the way the team's `pr-watch` tool sends its mail. While Outlook is
  still starting it answers "call rejected"; the script tries again once a second for up to a minute.
- The whole send is given 150 seconds. The folder is removed when the send ends, whatever happened;
  the app's log records only that a report was sent (and whether it waits in the Outbox), or why not.
- Tests never send mail: the test rig puts a recording mailer in place of Outlook.
