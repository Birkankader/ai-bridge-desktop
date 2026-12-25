# Chat text: one size for both sides, your messages on the right, and a font size setting

The chat text was out of proportion with the rest of the app: the interface was 12 to 13px while a reply was 16px and your own message 15px. Each message also carried a column with the time and who wrote it.

## What changed

**Your messages are on the right and the agent's on the left.** Your message hugs its text and reaches at most 85% of the column. The side says who wrote it, so the time and the name are gone. A screen reader still hears who wrote each message. The amber **Now** on a question waiting for you stays.

**One reading size.** Your messages and the agent's replies are the same size, and the message box goes with them: 14px at Medium in this release, 15px for messages and replies since [A roomier layout](../140-claude_desktop_like_layout/en.md). The titles of approval and question cards came down with them.

**Settings › Appearance › Font size** offers **Small**, **Medium** and **Large**. The choice applies at once to the whole interface, and a project can have its own, like before.

| Choice | Interface | Chat |
|------|------|------|
| Small | 12px | about 14px |
| Medium | 13px | 15px |
| Large | 15px | about 17px |

## Good to know

- This is the same `fontSize` setting as before. Any whole number from 8 to 32 written in `~/.ai-bridge/settings.js` still works, and the menu then shows it as **Custom**.
- A new install starts at **Small** today (this release started it at Medium). A file that already holds 14 stays at 14 until you choose.
- Ctrl +/- zoom is separate: it also scales icons and spacing.
- When a message was sent is no longer on screen. It stays in the session's records, and **Settings › Chat & notifications › Chat layout › Ledger** shows it beside each message.
