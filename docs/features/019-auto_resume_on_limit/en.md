# Auto-resume on usage-limit reset

> Related: ships on the `feat/auto-resume-on-limit-reset` branch (no PR/issue number yet).

When you hit your Claude usage or session limit, Claude Code posts a limit notice into the chat and the conversation stalls until your quota resets. **Auto-resume** lets the GUI pick the conversation back up for you the moment that reset lands — you don't have to sit and watch the clock, come back to a cold session, or remember to type "continue" hours later.

Under the hood it builds on the generic [Scheduled Messages](../018-scheduled_messages/en.md) engine: when a limit is detected, it schedules a "continue" message for the reset time, plus a 30-second safety margin. The backend then delivers a normal retry; it does not query an external usage service or claim that quota is available.

> **Available to everyone in Claude Code for Acme.** Scheduling and auto-resume do not require sponsorship. Claude authentication and usage limits still apply. Screenshots below are from the upstream version.

## The limit banner

When a limit notice appears in the chat, the GUI recognizes it and renders the limit sentence inline with a small action right after it — no separate popup, it lives on the message itself.

![The limit banner reading "You've hit your session limit · resets … · Auto-resume scheduled"](./assets/limit-banner.png)

*The limit banner: the CLI's own limit sentence, followed by the auto-resume state — here, "Auto-resume scheduled".*

What the banner shows depends on **when your quota resets**:

| Situation | What you see | What it does |
|-----------|--------------|--------------|
| Reset time is in the **future** | A **Schedule resume** action | Reserves a "continue" for the reset moment. |
| Reset is scheduled (auto-resume on) | An **Auto-resume scheduled** state (clock, orange) | Confirms it's queued; hover it to reveal **Cancel reservation**. |
| Reset time has **already passed** | A **Resume now** action | Sends a normal "continue" retry immediately; Claude decides whether quota is available. |

- The banner is derived from the conversation's own messages, so it **survives leaving and re-entering the session** — it's not a fleeting event that vanishes on reload.
- If auto-resume is turned **on** for the session, the schedule is placed for you automatically as soon as the limit appears, and the banner goes straight to the **Auto-resume scheduled** state. If it's off, the **Schedule resume** action is there for you to arm it by hand.

## The setting

The default lives in **Settings → General → "Auto-resume on usage limit"**. It's **off by default**.

![Settings → General showing the "Auto-resume on usage limit" toggle with its Sponsor (S) badge](./assets/settings-toggle.png)

*Settings → General in the upstream screenshot. Claude Code for Acme removes the Sponsor badge; the toggle is available to everyone.*

This toggle sets the **default that every new session inherits**.

Each session can still override the default on its own:

- Open the **slash-command panel** (type `/` in the composer) → **Model** section → **Toggle auto-resume**, sitting right **below "Toggle fast mode"**.
- Flipping it changes **only the current session** — it never touches the global default. This mirrors how per-model controls like fast mode work: a global default seeds each session, and any session can flip it on the fly.

## How resume works

The scheduled time is the reset reported by Claude plus a **30-second safety margin**. When it arrives, the backend sends a normal **"continue"** through the same composer path used for scheduled messages. The banner briefly reads *"Resuming…"*.

No Swttch helper, usage battery, quota polling or sponsor account is involved. The reported reset is an estimate: if a limit remains, Claude can return another normal limit response. This feature does not bypass provider limits or promise that capacity is available.

- The scheduler will not send before the reserved time, including after a wall-clock change or a very long delay.
- Cancelling or editing a reservation invalidates a pending timer. A live tab awaiting its delivery acknowledgement is not sent the same reservation again by a restore pass.
- Delivery retains the existing **at-least-once** recovery behavior: after a disconnected receiver or backend restart, a reservation without an acknowledgement may be delivered again. It is not an exactly-once guarantee.
- Typing before the scheduled retry cancels the pending reservation automatically. You can also cancel it from the banner.

## Reading the reset time — the CLI way

The reset time isn't fetched from any private or official API. It's parsed **straight out of the CLI's own limit-notice text** — the same sentence you'd read in the terminal (e.g. "…resets 2:40am"). This keeps the feature aligned with the project's core principle: **anything you can do from the `claude` CLI, you can do from the GUI**, without depending on undocumented or official-only interfaces. If the CLI can tell you when your limit resets, the GUI can act on it.

## Notes

- Auto-resume delivers a single **"continue"** — the same nudge you'd type by hand to pick a conversation back up.
- The banner and its actions are available to everyone.
- Because the whole thing rides on [Scheduled Messages](../018-scheduled_messages/en.md), a queued auto-resume behaves like any other reservation: bound to its session, and delivered the next time that session is attached if no tab is open at the moment it fires.
