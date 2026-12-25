# Repeating scheduled messages

A scheduled message can repeat: every hour, every day, every weekday or every week, in a time zone
you pick. It works on every agent, built-in and Claude Code, and it is the same
[scheduled message](../018-scheduled_messages/en.md) you already know, with a **Repeat** choice.

Last updated 2026-11-06.

## Creating one

Open the **Schedule a message** popover as before (type `/`, **Context**, **Schedule a message…**)
and choose **Repeat**:

| Repeat | What you set | Runs |
|--------|--------------|------|
| **Does not repeat** | The usual **When** | Once, as before |
| **Every hour** | The **minute** (0 to 59) | At that minute of every hour, by the time zone's clock |
| **Every day** | The **time** (`HH:MM`) | Every day at that time |
| **Every weekday (Mon–Fri)** | The **time** | Monday to Friday at that time |
| **Every week** | A **weekday** and the **time** | Once a week |

The **Time zone** starts as your computer's and can be any zone in the list (the box above the list
searches). With a repeat chosen the **When** choices are hidden: the first run is the next
matching time after you press **Schedule**, and the app (not the page) works it out. An hourly
message is the most frequent there is, and a chat can have at most **20** repeating messages.

Only a message you schedule yourself can repeat. The automatic resume after a usage limit never does.

## What a row shows

**This chat's scheduled messages**, in the user menu while the chat has one, opens a panel that lists a
repeating message with:

- how it repeats, for example *Every weekday at 09:00 · Europe/Istanbul*;
- the next run, as the usual "in 3 hours" and the exact time;
- the **last run** with its status;
- the buttons **Run now**, **Pause** or **Resume**, **Edit** and **Cancel**, which takes it off the list.

A message that is waiting for its single time has **Run now** too.

### The last run's status

| Status | Meaning |
|--------|---------|
| **sent** | The chat took the message |
| **not sent** | The chat refused the send (for example, while an update was being installed) |
| **missed** | The app was closed or the computer asleep for longer than the run's grace (below); nothing was sent |
| **the chat's folder was not known** | The run was due and the app did not know the chat's folder yet (a message an older release scheduled, whose chat was not opened since) |

Only the **admission of the send** is tracked. Whether the turn that follows succeeds is not.

## Run now, Pause, Resume

- **Run now** sends the message at once, the same way the app sends a run that came due. A repeating message **keeps its next run**; a message that was waiting for
  its single time is done once it is sent, as when it comes due. If a run comes due while a
  Run now is still being sent, that run is skipped (it moves on) instead of going out twice.
  The button shows the reason when it cannot send, for example when the chat's folder is not
  known yet.
- **Pause** stops the runs until you **Resume**. Resume sets the next run to the next matching time
  after now and clears the count of failed sends.
- After **3 sends in a row that the chat refused**, the message is paused by itself, and its row says
  *Paused after 3 sends failed in a row*. Resume clears it. A missed run, or a run whose chat's
  folder was not known, does not count as a failed send.

## A run that was missed

The app has to be running for a message to go out, and the timers do not survive a quit. So when a
run is late, the app decides by how late:

| Repeat | Grace |
|--------|-------|
| Every hour | 30 minutes |
| Every day, weekday, week | 2 hours |

- Late by **less** than the grace (the computer woke up five minutes after 09:00): the run is sent
  once.
- Late by **more**: it is **not sent**. It is recorded as *missed* and the message moves to the next
  matching time after now.
- Several missed runs never turn into several sends. At most one run goes out per wake-up.
- No window has to be open: the app sends the run itself. Only a message an older release scheduled,
  which does not name its chat's folder, can wait for one: it is tried again every few seconds while
  it is within its grace, and goes out as soon as the folder is known. When the grace runs out first
  it is recorded as *the chat's folder was not known*, and the message moves on.

A message that is waiting for its single time keeps its old behavior: it is sent when the app is back,
however late.

## Time zones and daylight saving time

- Hourly runs follow the zone's wall clock minute, and keep an hour apart when the clocks go back:
  the repeated hour has a run in each of its two passes.
- A daily, weekday or weekly time that does **not exist** that day (the hour skipped when the clocks
  go forward) runs at the first valid time after the gap, for example 02:30 becomes 03:00. An hourly
  run in that missing hour is left out.
- A daily, weekday or weekly time that exists **twice** (the hour repeated when the clocks go back)
  runs once, at the first.

## Good to know

- A run never switches a window to its chat: the app sends it to the chat directly, and the chat's
  views show it arrive. Each run goes out once (see
  [Scheduled messages](../018-scheduled_messages/en.md#when-the-message-is-sent)).
- A run that arrives while a turn is still running is queued like any message you send then; it
  counts as *sent*. There is no "skip if the last run is still going".
- The panel is per chat. The [Scheduled tasks](../158-scheduled_tasks/en.md) page lists the scheduled
  messages of every chat.
- Not there yet: cron expressions, "every N minutes", end dates and run counts.
- The list lives in `~/.ai-bridge/scheduled-messages.json`, in the same entries as before with a few
  more keys (`repeat`, `paused`, `pausedReason`, `lastRunAt`, `lastStatus`, `consecutiveFailures`;
  `sendAt` is always the next run). **An older version of the app reads such an entry as a one-off
  message: it sends it once and removes it.** An entry whose repeat this version cannot read is
  left in the file and not run.

## For developers

- The rules are in `scheduled/recurrence.rs` (pure, tested across zones and daylight saving time);
  the timers, the run bookkeeping and Run now are in `scheduled/mod.rs`. The time zone arithmetic
  is the `jiff` crate (the version already in `Cargo.lock`), with the time zone database bundled on
  Windows.
- The core sends a due run itself (`ChatSender` in `scheduled/mod.rs`, implemented in
  `handlers/scheduled.rs` by running the `SEND_MESSAGE` handler with no window). Before the send the
  reservation records the run as **`delivery { occurrence, userMessageId }`** (the run's `sendAt`, or
  `now:<id>` for Run now, and the id the message is sent with), and tells the chat's views; the record
  goes when the run is settled. A record found at a later wake-up is looked up in the chat (the task
  queue, the built-in agent's held messages and its journal's `turn_started`): found, the run is
  settled as sent; held, the same id is sent with `heldMessageId`; otherwise it is sent again under
  the same id. `SCHEDULE_MESSAGE` takes `workingDir` and `inputMode`, `UPDATE_SCHEDULED_MESSAGE`
  takes `inputMode`.
- `RUN_SCHEDULED_MESSAGE { sessionId, id }` sends now and answers once the chat took it; `UPDATE_SCHEDULED_MESSAGE` takes `paused` and
  `repeat` (`null` makes the message a one-off one, with `sendAt`); `SCHEDULE_MESSAGE` takes `repeat`
  and then needs no `sendAt`.
