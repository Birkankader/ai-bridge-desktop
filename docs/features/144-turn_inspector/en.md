# Look at a turn step by step

A turn on the built-in agent is not one request: it is a series of model requests and tool calls, some of
which are retried, wait for your approval or fail. When a turn feels slow, costs more than it should or
ends in an odd way, you can look at it step by step, with the time and the tokens of each.

## Where to open it

On a chat of the built-in agent, open the **⋮** menu in the top bar and choose **Look at a turn step by
step** under **Diagnostics**, next to **Raw records (JSON)**. A child chat (one a subagent works in) has
it too. Chats on Claude Code or another external agent do not: their transcripts are not this journal.

## What it shows

- **The turn picker** at the top lists every turn of the chat, newest first, as "Turn 12 · 14:03 · the
  first words of your message". The newest is selected when the dialog opens. Only the newest 500 turns
  are listed, and the dialog says so when there are more. Every turn is listed, also one you took back
  with **Regenerate** or **Edit and resend…**, so "Turn 12" can differ from the number of messages you see.
- **The summary** of the selected turn: how it ended (completed, failed, stopped, out of turns, running, interrupted or
  unknown), how long it took, how many model requests it made and how many of them were retries, the
  tokens in, of which cached, and out, the tool calls, how many failed, how many the app refused to run,
  and how long the turn waited for your approvals.
- **The ordered list of steps.** Each row shows when it started ("+12.4 s" from the start of the turn),
  how long it took, and a thin bar for its share of the turn's time.
  - **A model request** names its purpose (a reply, a summary, a goal check, a title), the model, how many
    messages and how many KB were sent, the **time to first token**, the retries with their cause (an HTTP
    status, or a connection that failed) and the wait before each, the tokens in (with how many came from
    the provider's cache) and out, and what came back: how much text, how much thinking and how many tool
    calls, or the error it ended with.
  - **A tool call** shows the tool and the same short preview the cards use, how long it **waited for your
    approval** and what you answered, how long it ran, the size of its result, and if it failed, the first
    line of the error. **Not run** means the app refused the call before running it, for example because
    the model sent arguments that were not valid JSON; the reason is the first line of what the model was
    told.
  - **Other steps** are one line each: a summary made, long tool results cut to fit, the model changed,
    a continue the app asked for, a task handed to a subagent or its results delivered, a hook's context,
    the wait before a retry, an error.
- A turn too large to list whole shows the first 2,000 steps and says how many more are not listed.

"Cache not reported" in the summary means the provider said nothing about its cache for this turn. It is
not the same as zero cached tokens.

## Checking a number against the source

The list is a summary the app works out from the chat's journal. Under every row, **Raw records**
opens the journal records that row was computed from, whole and unedited, including the provider's own
frames where a record carries them. The summary has the same button for the records of the turn's own
start and end, where its status, its end and its length come from. The streamed frames of a request are not repeated there (there can be
thousands); **Raw records (JSON)** in the ⋮ menu holds them.

## What it does not do

- It does not update while a turn runs. A running turn says so; press **Refresh** to read what is on disk.
- It shows no cost: the app does not price tokens.
- It does not compare turns or draw charts over time. Settings › Usage, with its **Monitor**, covers
  chats and days.
- A task handed to a subagent is one line in its parent's turn. Its own requests are inspected in the child
  chat.
- It reads only. Nothing is sent anywhere and nothing in the chat or in your files is written (at most the chat's
  page index, a cache the app rebuilds, is brought up to date); an older turn is read straight from the
  journal, so a turn of a very large chat costs a read, not memory. A turn bigger than 512 MB is read up
  to that size and the list says it stops early; as the end of such a turn is never read, its status says
  unknown and its length is left out.
