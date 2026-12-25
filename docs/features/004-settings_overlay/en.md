# Settings Overlay (retired)

> Related: [PR #137](https://github.com/Swttch/swttch/pull/137)

## What's new

**The Settings overlay is gone.** Settings is an ordinary page of the app shell now: the rail beside it is the
settings navigation, and the chat it was opened from stays alive in the background. Keeping a chat streaming
while Settings are open still works — that is now a property of the page, not of an overlay.

This document is kept so the history is readable. Nothing in the app opens Settings as an overlay or in a
separate settings window any more, and there is no "Open Settings as" setting.

## What used to be here

The overlay was a dialog drawn over the conversation, with a scrim, an X button, a backdrop click and Escape to
close it, plus a preference under Settings → Appearance that could open Settings in a separate editor tab instead.
All of that was retired in favour of the page described above:

- No backdrop, X button or Escape-to-close. **Back to chat** at the top of the rail leaves the page, returning
  to the session it was opened from.
- No "Open Settings as" preference. A value a settings file still carries is ignored, not deleted.
- The session rail (and the chat state it holds) is kept mounted while a settings page is shown, so a streaming
  reply is not interrupted and going back restores the same session and scroll position.

## Good to know

- `Ctrl+,` opens Settings and, when Settings is already open, takes you back to the chat.
- The user menu at the foot of the rail and the gear button beside it open Settings. The command palette and every
  "configure this" link open the page or the setting they name, in this window.
- See [Every setting has a page you can name](../061-findable_settings/en.md) for the rail and the search, and
  [Find things in Settings and the menus](../231-find_things_in_settings/en.md) for today's pages.
