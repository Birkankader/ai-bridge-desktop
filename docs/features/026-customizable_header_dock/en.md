# Pick which header icons stay out, and in what order (retired)

> Related: [#251](https://github.com/Swttch/swttch/pull/251)

## What's new

**The dock is gone.** The top bar now ends in the panels button, the **Subtasks** button of a built-in chat that
has subtasks, and a plain ⋮ menu, with no eye icons, no drag handles and nothing to arrange: see
[a simpler top bar](../134-simpler_top_bar/en.md).
A dock layout saved by an earlier version is ignored.

This document is kept so the history is readable.

## What used to be here

The right side of the chat header holds a single **more (⋮) menu**. Everything the header can open lives inside it, and you can pull the ones you reach for out into a **dock** beside ⋮.

## What was wrong

Every new feature used to add another icon to the right of the session title: the usage battery, scheduled messages, background tasks, the remote tunnel, settings, and open-new-tab. Six of them.

**The header splits one row between the session title on the left and the icons on the right.** So every icon added took width from the title. Open the plugin in a narrow tool window and the title is down to a few characters.

![A header crowded with six icons, the session title truncated mid-sentence](./assets/header-before.png)

*Every icon turned on, in a narrow window. Six of them line up on the right while the title on the left cuts off at "Explain in 8 numbered sentences why …".*

The icons also **matter to different people in different amounts.** Someone opens background tasks all day; someone else never does. The icon took the same space either way.

## One ⋮ by default

Configure nothing and the right side holds **just the ⋮**. Open it and you find four items:

- **Background tasks**
- **Scheduled messages**
- **Resources & tasks** — the drawer with the runtime queue and what each chat is using
- **MCP Servers** — the same dialog `/mcp` opens

Clicking one does exactly what its icon does, and the space the icons gave up goes to the title. **Settings** is no longer here: it opens from the user menu at the foot of the session rail, or with `Ctrl+,`. A layout that had it docked simply opens without it.

## Pull out what you watch

Some of these you do want in view — how many background tasks are running is no help if you have to open a menu to see it. So the space left of ⋮ is a **dock**, and you choose what sits there.

Each row of the ⋮ menu handles three things.

1. The **eye icon** at the far right puts that item in the dock, or takes it back out
2. The **drag handle** at the left (six dots) reorders the list when you move it up or down — the other rows slide out of the way as you go, and docked icons follow this same order
3. Clicking **anywhere else on the row** runs the item and closes the menu

Your arrangement is saved and comes back next time. It also stays put across projects — the dock is a toolbar you navigate by muscle memory, and icons that move between projects work against that.

## Three gestures in one row, without collisions

When a single row can be dragged, clicked to run, and toggled, it is easy to trigger the wrong one. So the three occupy **entirely separate spots**. Dragging only starts from the handle on the left, only the eye on the right changes what's docked, and clicking between them runs the item. Hovering the handle lifts its background slightly, so where to grab is visible too.

## Docking something doesn't remove it from the menu

An item you pull into the dock **stays in the ⋮ menu.** Once you have learned where to find a feature, changing your layout should not make it disappear from there. Docked or not, clicking it in either place does the same thing.

## The menu shows live state too

Each row carries the **same information** its docked icon would show, so you can see the current state before deciding to pull it out.

- **Scheduled messages / Background tasks** — the icon changes colour while active, with a count badge on the right. **At zero, no badge appears** — an empty badge says nothing the icon alone doesn't
- **Resources & tasks / MCP Servers** — one-shot actions with nothing ongoing to report

A docked **Scheduled messages** or **Background tasks** icon only shows up once there is something to show (a reservation, a task). Until then it waits in the menu.

## Using it from the keyboard

- `↑` `↓` move between the items, `Home` and `End` jump to the first and last, and `Enter` runs the focused one
- `Tab` also reaches each row's handle and eye
- `Esc`, a click outside, or moving focus out of the menu closes it, and focus returns to ⋮
- To reorder without a mouse, focus a handle, press `Space` to pick the row up, `↑` `↓` to move it, and `Space` again to drop it. A cancelled reorder is never saved

## What changed in AI Bridge

The dock had been left without a way in — the ⋮ menu showed a fixed list and nothing put icons beside it. It is back, with these differences from the upstream version:

- **The usage battery, the remote tunnel and the account switcher are gone**, together with the features behind them
- **Open new tab is no longer a dock item.** Its `+` button always sits next to the session picker, so it had an eye that could not do anything
- **Resources & tasks and MCP Servers can now be docked** — they used to be fixed rows of the menu
- A layout you saved with an earlier version still opens: items that no longer exist simply drop out, and the rest keep your order. A feature added later lands at the bottom of the list, not docked
