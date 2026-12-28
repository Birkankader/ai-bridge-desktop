# Live scenes: a landscape that moves behind the app

A theme can be a **live scene**: rain on a neon street, northern lights, a campfire, cherry blossoms,
a koi pond. The scene moves behind the whole window, and the app's colours follow it. There are 31.

Last updated 2026-12-28.

## Turning it on

Settings › Appearance › Color theme: pick **Live scene**, then a scene from the pictures under it. It
changes at once, in every window. **Move the scene** off keeps the scene as a still picture.

A project can have a scene of its own (the **This project** tab), as with every color theme.

## What you see

- A new chat shows the scene almost as it is. Once you write, the middle of the page darkens so the text
  stays easy to read, and in a wide window the scene stays clearer at the sides.
- The sidebar, Settings, Jira & PRs and the other pages let it through too. Menus, dialogs, the side
  panel and the message box stay solid.
- It works in both chat layouts, Classic and Ledger. The colours are dark in every scene.

## When it stands still

The scene is one still picture while your system asks for less motion, while **Low-resource mode** is on
and behind the Office page. Settings then says why, and **Play anyway** beside it moves the scene on this
computer all the same. It slows down while another program is in front and stops while the window is
hidden. If a scene cannot be drawn, the app shows the theme's plain colours.

## Notes

- The theme is `"theme": "scene"` with `"sceneTheme": { "id": "neon-rain", "motion": true }` in
  `~/.ai-bridge/settings.js` or in a project's `.ai-bridge/settings.json`.
- A test holds the text of every scene to a contrast of 4.5:1 over the brightest thing a scene can show, on
  the pages and in the sidebar.
- The scenes come from [Claude Terminal](https://github.com/Sterll/claude-terminal) by Yanis Benyacine, under
  the GNU GPL version 3 (`webview/src/theme/scenes/LICENSE`). Its background sounds and its theme editor
  are not part of this.
