# Repeating scheduled messages

A scheduled message can repeat: every hour, every day, every weekday or every week, in a time zone
you pick. It works on every agent, built-in and Claude Code, and it is the same
[scheduled message](../018-scheduled_messages/en.md) you already know, with a **Repeat** choice.

Last updated 2026-11-05.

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

**Scheduled messages** (the panel from the user menu) lists a repeating message with:

- how it repeats, for example *Every weekday at 09:00 · Europe/Istanbul*;
- the next run, as the usual "in 3 hours" and the exact time;
- the **last run** with its status;
- the buttons **Run now**, **Pause** or **Resume**, **Edit** and **Delete**.

A message that is waiting for its single time has **Run now** too.

### The last run's status

| Status | Meaning |
|--------|---------|
| **sent** | The chat took the message |
| **not sent** | The chat refused the send (for example, a window could not start a turn) |
| **missed** | The app was closed or the computer asleep for longer than the run's grace (below); nothing was sent |
| **no window was open** | The run was due and no window was open to send it |

Only the **admission of the send** is tracked. Whether the turn that follows succeeds is not.

## Run now, Pause, Resume

- **Run now** sends the message at once, through the same window and the same send path as a
  run that came due. A repeating message **keeps its next run**; a message that was waiting for
  its single time is done once it is sent, as when it comes due. If a run comes due while a
  Run now is still being sent, that run is skipped (it moves on) instead of going out twice.
  The button shows the reason when it cannot send, for example when no window can.
- **Pause** stops the runs until you **Resume**. Resume sets the next run to the next matching time
  after now and clears the count of failed sends.
- After **3 sends in a row that the chat refused**, the message is paused by itself, and its row says
  *Paused after 3 sends failed in a row*. Resume clears it. A missed run or a run with no window
  does not count as a failed send.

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
- A run that comes due while no window is open (for example just after the app starts, before its
  window is up) is tried again every few seconds, so it goes out as soon as a window is there, as long
  as it is within its grace. Only when the grace runs out with no window is it recorded as *no window
  was open*, and the message moves on.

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

- Each run switches the window that sends it to the chat, as a one-off scheduled message does. An
  hourly message to a chat you are not looking at will pull that window over each hour. Sending
  without switching, for an idle built-in chat, is not done yet.
- A run that arrives while a turn is still running is queued like any message you send then; it
  counts as *sent*. There is no "skip if the last run is still going".
- The message list is per chat; there is no list of every chat's schedules.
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
- Each delivery of a repeating message, or of a Run now, to a window carries an **`occurrence`** (the
  run's `sendAt`, or `now:<id>` for Run now), which the window echoes in
  `SCHEDULED_MESSAGE_DELIVERED`. A repeating message keeps its id, so the occurrence is how the
  window tells the second run from a repeat of the first, and how the core ignores the answer of an
  earlier run. A one-off message's delivery is as it was, without one.
- `RUN_SCHEDULED_MESSAGE { sessionId, id }` sends now; `UPDATE_SCHEDULED_MESSAGE` takes `paused` and
  `repeat` (`null` makes the message a one-off one, with `sendAt`); `SCHEDULE_MESSAGE` takes `repeat`
  and then needs no `sendAt`.
