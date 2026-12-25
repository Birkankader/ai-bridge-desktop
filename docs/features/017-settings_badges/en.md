# Settings Badges

> Related: this feature ships on the `feat/auto-resume-on-limit-reset` branch.

> The **S** badge is gone, because AI Bridge has no sponsor-only features. The **C** badge is as described here, and a **P** badge marks a setting that the open project overrides.

The Settings screen holds a mix of different kinds of options — some are real Claude Code CLI settings the GUI is editing on your behalf, others are extras that come with sponsoring the project. To make that distinction obvious at a glance, certain setting rows carry a small labelled **badge** right next to their title. Hover a badge and a tooltip tells you exactly what kind of setting it is.

![The settings screen showing the S and C badges next to setting rows](./assets/general-badges.png)

*The settings screen in an earlier layout. Notice the small S and C chips sitting next to certain rows.*

## The two badges

There are two badge variants today, each a tiny letter chip:

| Badge | Glyph | Color | Meaning | Tooltip |
|-------|:-----:|-------|---------|---------|
| **Sponsor** | `S` | Blue | This row belongs to a **sponsor-only feature** | *Sponsor-only feature* |
| **Claude Code native** | `C` | Orange | This row edits a **real Claude Code CLI setting** | *This row edits a setting of the Claude Code CLI itself, not an AI Bridge setting.* |

They're intentionally small and unobtrusive — a quiet signal, not a banner. The chip has an accessible name (the same sentence as its tooltip) and is reachable by keyboard, so the question "what am I actually looking at?" is answered for pointer and keyboard users alike.

## Sponsor badge (S)

The **S** badge marks a setting that belongs to a **sponsor-only feature**. When you see it, you know that row is one of the extras unlocked by supporting the project.

![The Sponsor badge tooltip reading "Sponsor-only feature"](./assets/sponsor-tooltip.png)

*Hovering the blue **S** badge shows "Sponsor-only feature".*

Claude Code with GUI stays free to use, and sponsoring is what keeps this independent, JetBrains-first project moving forward. Supporting the project unlocks every sponsor-only feature — the ones wearing this badge — plus all future ones, automatically. So think of the **S** badge as a friendly bookmark: it points out the goodies that come with sponsoring, in case you'd like them. If you'd rather not, that's completely fine — the core experience is free and stays free.

For example, **Auto-resume on usage limit**, which was in Settings then, carried the **S** badge.

## Claude Code native badge (C)

The **C** badge marks a setting that is a **real Claude Code CLI setting** — the GUI is simply giving you a nicer way to edit it. This is different from a GUI-only convenience setting that lives only in the app. When you change a **C**-badged option, you're changing something the `claude` command-line tool itself understands.

![The Claude Code native badge tooltip with a docs link icon](./assets/claude-native-tooltip.png)

*Hovering the orange **C** badge shows that the row edits a Claude Code CLI setting, with a link icon that opens the official docs for that setting.*

When the setting maps to an official Claude Code settings key, the tooltip includes a small external-link icon. Click it and the **official Claude Code documentation** for that exact key opens in a new browser tab — a one-click way to read the authoritative description straight from the source. Because the tooltip has a clickable link in this case, it's interactive: you can move your pointer off the badge and onto the link without the tooltip disappearing.

For example, **fileSuggestion** in Settings → Chat & notifications → Advanced carries the **C** badge, and its tooltip links straight to that setting's page in the official docs.

## Where you'll see them

Badges show up wherever a setting row needs one of these signals — most visibly in **Settings → Agents & models**, on the **Claude Code** tab, and elsewhere in the settings screens next to native CLI options. You don't need to hunt for them; they simply appear on the rows they apply to.

## Notes

- Badges are **informational only**. They never change what a control does — they just label what kind of setting it is.
- A single row can only be one kind, so you'll see at most one of these two per setting.
- The **C** badge's docs link always opens the official Claude Code documentation in a **new tab**, so you never lose your place in the app.
