# Report a bug by mail

A bug button at the foot of the session rail opens a short form. What is filled in there goes by mail
to the address set in Settings, through the company's own mail server, with the app's version, the
system and, unless left out, the end of the app's logs. Nothing goes to a ticket system or to the
original project.

Last updated 2026-11-26.

## Setting it up

The form needs an address to send to, and there is none by default.

1. Open **Settings › About & diagnostics** and find the **Bug reports** box.
2. **Send reports to**: one address, or up to five separated by commas. It saves when you leave the
   field; an address the app could not send to is refused and says why.
3. **Mail server**: `mail.example.com`, port `25`, unless your company uses another relay. There is
   no password: a mail server takes mail for its own company's addresses from inside its network.

All three are global settings (`bugReportTo`, `bugReportSmtpHost`, `bugReportSmtpPort` in
`~/.ai-bridge/settings.js`). A project's `.ai-bridge/settings.json` cannot set them, so a cloned
repository cannot send your logs somewhere else.

## Sending a report

1. Click the **bug** beside your name at the foot of the rail, or choose **Report a bug** in the
   command palette (Ctrl+K).
2. Fill in **Title** and **What happened?**; **Steps to reproduce** is optional. Pick a **Severity**
   (Low, Medium, High) and give **Your email address**: the mail comes from it and replies go to it. The
   address is remembered on this computer for the next report.
3. **Attach files** adds up to five files, 10 MB together. A screenshot on the clipboard can be pasted
   into the form (Ctrl+V) and is added as a file.
4. **Attach the app's logs** is on: the last 256 KiB of `desktop.log` and `webview.log` go with the
   mail. They can hold chat text and file paths; turn it off for a report that must not carry them.
5. **Send**. The form stays open while the mail server answers, then says **Report sent** and names the
   address, or says why it was not sent and keeps everything you typed.

Until an address is set the form says so, with **Open settings**, and **Send** stays off.

## What the mail holds

- Subject: `[AI Bridge] Bug report (<severity>): <title>`.
- From and Reply-To: the address in the form. To: the addresses of the setting.
- The text: the title, severity, who reported it, what happened, the steps, then the app's version, the
  operating system, the web view, the page the window was on, the chat and its folder when there was
  one, and when it was sent. Its labels follow the app's language (Turkish or English).
- The attached files, and the two log ends when they were left on.

## When it is not sent

| What the form says | Why |
|---|---|
| The mail server could not be reached | No route to the server: off the company network or VPN, a wrong server name or port, or a firewall. |
| A secure connection to the mail server failed | The server offered TLS and its certificate is not one Windows trusts for that name. The app does not fall back to plain text. |
| The mail server did not accept the report | The server answered with a refusal; its own words follow (an unknown recipient, a sender it does not take). |
| The report is too large for the mail server | The server's size limit is smaller than the mail; attach fewer files or leave the logs out. |

## How it works

- The window sends `SEND_BUG_REPORT` with the form; the core (`ai-bridge-core::bug_report`) checks it,
  reads the recipients and server from the global settings only, builds one MIME message (base64
  parts, the subject in RFC 2047 words, file names in RFC 2231) and sends it with its own small SMTP
  client: `EHLO` (`HELO` for a very old server), `STARTTLS` whenever the server offers it, then
  `MAIL FROM`, one `RCPT TO` a recipient and `DATA`. The certificate is checked against the roots the
  system trusts, so a company CA in the Windows store counts.
- No authentication: the feature is for an internal relay that takes mail for internal addresses.
- Nothing of the report is written to disk; the app's log records only that a report was sent, or why
  not.
- Works from a paired device too: the mail leaves from the computer that runs the app.
