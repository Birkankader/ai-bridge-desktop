# Mail: a summary of your inbox, and a draft when somebody waits for your answer

While AI Bridge is open it can look at your Outlook inbox every few minutes. Each new mail gets a summary of a sentence
or two, and a Windows notification tells you when one waits for your answer. For such a mail a reply is drafted too. **You
decide whether it is sent:** nothing leaves until you press **Send** and say yes. No mail is moved or deleted.

It is **off until you turn it on**, because the text of your mail then goes to a model.

## Turn it on

1. Open **Mail** under New chat in the sidebar, or find it with `Ctrl+K`.
2. Read where the text goes: the page names the model and the server of the provider you use.
3. Press **Turn on**. The first time, the mail of the last 24 hours is read.

You need Windows and **Outlook (classic)**, open on this computer. AI Bridge asks for no password: it reads the inbox of
the Outlook that is running, and never starts it. The new Outlook cannot be read by other programs.

## The page

| Part | What it shows |
|------|------|
| **Waiting for your answer** | The mails in which somebody waits for your reply, with what they ask and until when |
| **Other mail** | The summaries of the rest, by day |

- **Open in Outlook** shows the mail itself.
- **Done** takes a mail off the waiting list, and **Back to waiting** puts it back. A mail you answer in Outlook, or that
  leaves the inbox, goes off the list by itself at the next read.
- **Read now** looks at once. The list beside it sets how often the inbox is read: every 5 minutes to every 4 hours,
  15 minutes unless you change it.
- The number on the **Mail** row of the sidebar is how many mails wait for your answer.

The summaries are in Turkish unless you choose English under **Settings › Appearance › Language of automatic texts**
([more](../245-language_of_automatic_texts/en.md)).

You are told of a mail once. Several that came together are one notification.

## The drafted reply

Under each mail that waits for you stands a draft of your reply. It is made soon after the notification, also for mails
that were waiting already. Like the summaries it is in Turkish unless you choose English in the settings, whatever language
the mail is in.

1. Read it and change what you like. Your changes are kept when you leave the page.
2. Fill in the places in square brackets, such as *[which day suits you]*. The model puts them where only you know the
   answer.
3. Press **Send**. AI Bridge asks once more and names who gets it. After your yes, the reply leaves from your own Outlook
   account, over the quoted mail, as if you had answered there.

- The reply goes to the sender only, not to the others on the mail. To answer everyone, use **Open in Outlook**.
- When the sender asked for replies to go to somebody else, that name is shown.
- When Outlook is closed or refuses, the draft stays and the mail still waits.
- If you do not want the draft, leave it, or press **Done**.
- When a draft could not be written, it is tried again at the next reads. **Read now** tries at once.

## People who get no draft

You choose whose mail gets no draft. Their mail is still summarized, and it still waits for your answer.

- Press **No drafts for this person** under a mail that waits for you. Its sender goes on the list, by their e-mail address
  when Outlook knows it. A draft you did not change goes away; one you changed stays.
- Or open **People who get no draft** at the top of the page and write who it is:

| Write | Who gets no draft |
|------|------|
| `Ece Su` | A sender with exactly this name in Outlook |
| `ece.su@example.com` | This address |
| `@example.com` | Everybody at this domain |

Capital letters do not matter. Take somebody off the list with the X beside them: mail of theirs that still waits gets its
draft at the next read. The list stays when you turn mail off.

## What is read, sent and kept

- **Read:** new mail in the inbox of your default Outlook account. Other folders, other mailboxes, attachments and
  meeting requests are left out.
- **Sent:** the sender, the receivers, the subject and the first 4,000 characters of the text go to your provider's side
  model, or to its chat model when it has none, and nowhere else. For a draft the first 10,000 characters of a mail that
  waits for you go to the same model, unless its sender is on your list of people who get no draft.
- **Not read:** a mail marked private or confidential, or protected by your company. It is only listed.
- **Kept:** the summaries, senders with their addresses, subjects and drafts, on this computer, for two weeks
  (`~/.ai-bridge/mail-digest.json`). A draft goes once it is sent or you answered in Outlook. Never the text of a mail.
  **Turn off** deletes them all, except your list of people who get no draft (`~/.ai-bridge/mail.json`).

A mail is written by somebody else, so what it says is never an instruction: the model that reads it has no tools, and
all it can do is fill in a summary and a draft that you read first.

## Good to know

- The model can be wrong about who waits for an answer. The summary of every mail is on the page, so look there too.
- It can be wrong in a draft as well, so read it before you send it. A sent mail cannot be taken back.
- Outlook warns before another program reads mail when Windows finds no up-to-date antivirus on the computer. Allow it, or
  the inbox cannot be read.
- On a [paired device](../116-access_from_another_device/en.md) you see the same page, without **Open in Outlook**
  and without **Send**: a draft can be read there and is sent on the computer.
