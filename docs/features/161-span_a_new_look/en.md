# Span: a new look

The whole app has a new look. Nothing moved: every button, row and page is where it was, and the widths and
sizes of the Claude Desktop-like layout are the same. What changed is how it is drawn: more depth, more
light, and motion where something happens.

The idea is the product's own name. A bridge is a span, and the look is light crossing one: the accent
colour runs into a cooler tint of itself, and that gradient is used only for what acts, what is selected and
what is working.

## What you will notice

- **The welcome screen.** A new chat opens under one span of a bridge, drawn in light when the screen
  arrives, with the app's name in a serif face under the mark. The starters are raised chips that lift under
  the pointer.
- **The composer floats.** It has a soft shadow under it and glows in the accent when you type in it. While
  a turn runs, one arc of light travels around its edge: that is the app's "working" sign. The send button
  carries the gradient.
- **The rail.** A wash of the accent at its top, the open chat marked by a short bar of light at the start
  of its row, a raised key for the chosen side of Chat | Code, and a lit plus on New chat.
- **Dark is deeper.** The dark theme's ground is darker than before, so raised surfaces, shadows and the
  gradient read as light. The light theme keeps its colours.
- **Replies.** Tables are rounded cards with a header band, in the reading face instead of the code face.
  Code blocks have rounder corners and a header strip. Your own messages have a soft wash and a tucked
  corner. A quote has a bar of the gradient.
- **Cards and fields everywhere.** The cards of teams, subagents, skills, tasks and Jira issues lift under the
  pointer. Settings sections are raised cards. A field glows in the accent when it has the keyboard, a
  switch that is on carries the gradient, and a filled accent button is the same everywhere.
- **What opens.** Dialogs, menus and the command palette arrive with a short rise instead of appearing, and
  the window behind a dialog goes softly out of focus. The command palette (Ctrl+K) is a glass panel with
  wider rows.
- **"Thinking".** The light crosses the word instead of the word fading in and out.

## Themes

- **Light** and **Dark** take all of the above.
- **Modern Technical** and a **custom theme** take it in their own colours: the gradient starts at the
  theme's accent.
- The app's mark keeps its own colours, as before.

## Motion and slower computers

- Motion answers something: a thing opened, a turn is running, the welcome screen arrived. Nothing else
  moves by itself.
- With **reduced motion** turned on in the operating system, every animation and transition is off and the
  running composer shows a still gradient edge.
- **Low resource mode** (Settings › Appearance) keeps the look and drops what repaints every frame: the travelling arc,
  the blur behind dialogs and the palette, and the glow of the welcome screen.
- On a window shorter than 700px the welcome screen leaves the picture out and keeps the words.

## Also fixed

- The primary button of the Teams, Subagents and Skills tabs (**New subagent**, **Customize**, **Save**) drew the
  normal text colour on the accent, which was hard to read in both themes. It now uses the accent's own
  text colour.

## What to keep in mind

- This release was checked in the real app on Windows in the light and dark themes: the welcome screen, a
  chat with a table and code, the agent list and editor, and Settings. The Modern Technical and custom
  themes, right-to-left languages and the Linux and macOS web views were not looked at.
- The design is written down in
  [docs/desktop/design/span-2026-11-12.md](../../desktop/design/span-2026-11-12.md).

## Related

- [Claude Desktop-like layout](../140-claude_desktop_like_layout/en.md): the layout this look is drawn on.
