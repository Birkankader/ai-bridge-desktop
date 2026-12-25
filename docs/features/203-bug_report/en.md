# Report a bug

A bug button at the foot of the session rail opens a short form. Where it goes depends on the build:

- **The published app** opens the report as a filled-in issue on
  [GitHub](https://github.com/Birkankader/ai-bridge-desktop/issues) in your browser.
- **A build made for an organization** (`AI_BRIDGE_ORG_BUG_REPORT_TO`, see "Organization builds" in
  `AGENTS.md`) sends it by mail from your own Outlook account to that organization's address.

There is nothing to set up in either: no address to type, no mail server, no setting.

Last updated 2026-12-25.

## On GitHub

1. Click the **bug** beside your name at the foot of the rail, or choose **Report a bug** in the
   command palette (Ctrl+K).
2. Fill in **Title** and **What happened?**; **Steps to reproduce** is optional. Pick a **Severity**.
3. **Continue on GitHub** opens a new issue in your browser with all of it filled in. Read it, paste
   screenshots into it if you have any, and create it there. You need a GitHub account.

An issue is public. It holds what you wrote, the app's version, the operating system and the web view.
The chat, its folder, the page you were on and the logs are left out.

An address can carry about 2,000 characters. When the report is longer, the page that opens says so
and the form offers **Copy the report**: paste it over the text on the page.

The rest of this page is about a build that sends reports by mail.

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
or the browser on the computer takes the report and can stop there to ask something, where nobody on
the phone would see it.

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

- The form asks the core with `GET_BUG_REPORT_TARGET` where reports go. Without an address,
  `bug_report/issue.rs` builds the address of the issue page and the Host opens it.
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
