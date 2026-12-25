# The Ledger view: a second interface you can switch on and off

The Ledger view draws the whole app a second way. A chat reads like a ledger: each record's time
stands in a margin beside a thin line, your message is a line of large type instead of a bubble,
and the agent's steps are rows that lead to their result with a dotted line. The colours are ivory and
graphite with one blue, kept for what is working. A question the agent asks you, such as a command to
approve, is drawn in reverse (an ivory card at night, a graphite one by day), so it stands out without
a colour. **Jira & PRs**, **Subagents & skills** and Settings follow the same rules.

Nothing moves and nothing is removed: every button, page, shortcut and setting is where it was. Only
the look changes, and the classic interface is exactly as before while **Classic** is chosen.

Last updated 2026-12-09.

## Turning it on and off

Settings › Chat & notifications › **Chat layout**: pick **Ledger**. It works at once in every window,
and the choice is on the same page in both interfaces, so you can always pick **Classic** again there.

The choice is saved for all projects, as `ledgerView` in `~/.ai-bridge/settings.js` (off by default). A
project's settings never turn it on or off.

## What you see

- **The margin** shows when each message and reply was written, level with its first line. A step
  has no time there. Point at a record and its number in the chat's journal (`#0407`) appears under
  the time, or on the step's own line. A record that is still working is drawn in blue. Chats of
  Claude Code, OpenCode and DeepSeek Harness have no numbers.
- **Your messages** are left aligned in larger type, with no bubble. The arrow that folds a turn's
  reply appears when you point at the message, and stays while the reply is folded.
- **The agent's replies** have no name over them; your messages are the large lines, its replies the
  smaller text.
- **The agent's steps** are rows: what was done, the file or command it was done on, a dotted line to
  the result. A file is shown by its last two parts (`provider/http.rs`); point at it for the whole
  path. A row that runs is blue, and a group of steps shows its count at the end of its line.
- **The session rail** is a tree. Pinned chats and the environments are parts of the rail, each under
  a small heading with a line to the edge. An environment's name has its arrow in front, and its chats
  hang one step in, from a thin line dropped from that arrow. The chats a chat started hang one step
  further in, from a line of their own, and the arrow that shows them sits on the parent's line, so a
  chat with children starts where its neighbours start. The open chat is marked on the line in blue.
  The pages (Scheduled tasks, Jira & PRs, Subagents & skills, Office) come right after New chat, and
  the search's shortcut shows only while you point at it or type in it.
- **An approval** is a reversed card above the composer; its options are unchanged.
- **The composer** keeps its place and keys; the arc that runs along its edge during a turn is blue.
- **Jira & PRs**: column headings and issue keys in a monospaced face, flat cards, worklogs waiting for
  you in a reversed strip. A pull request opens as a page over the list's tab instead of a dialog:
  Back to the list, its verdict and Merge at the top, its number, age and commit in the margin, its
  title in large type with the agent's score in a ring beside it, and under that the crossing from the
  branch to its target, the five gates on one line that lights blue as far as it is open. The tabs are
  underlined, and each review comment has its severity in the margin and a box to choose it; the bar
  that posts the chosen ones turns reversed once one is chosen.
- **Subagents & skills**: lists of rows instead of cards. A team's row has its mark in the margin, its
  name large, its subagents, its figures and its steps drawn as a small graph, with Start a chat and
  Edit. Subagents and skills are grouped by where they come from (yours, a plugin's, the app's),
  each a row with its mark in the margin, its file name in the monospaced face, two lines of what it is
  for, its facts as small tags, and its switch; the whole row opens it. The editors of a subagent and a
  team show the name in large type with where the file lives, the subagent's switch or Start a chat at
  the side, and each field on a row with its name in the margin. A subagent's tools and a team's
  subagents are chips that fill in when chosen, and the subagent editor's Save stays in a bar at the
  foot with whether there are unsaved changes.
- **Settings**: the boxes open into sections, each with a small monospaced heading over a line, and
  the rows sit between thin lines. A row that saves one setting shows its key in the margin, the name
  it has in your settings file (`ledgerView` and `idleCompaction` in `~/.ai-bridge/settings.js`,
  `language` in Claude Code's `settings.json`); a row that saves something else, such as a provider
  profile, leaves its margin empty. The page you are on is marked with a bar of ink in the settings
  list, as the open chat is in the sidebar. When the settings column is narrower than about 960
  pixels, the keys are left out and the page keeps its usual width.

Two typefaces come with the view, Mona Sans for text and Martian Mono for code and the record. They are
part of the app (no download from the internet), and a window in the classic interface never loads
them. Characters outside Latin scripts use the classic faces.

## Colour themes

- **Light**, **Dark** and **System** choose the view's day or night palette.
- **Modern Technical** shows the night palette.
- **Custom** keeps your own colours; the view brings its type, layout and motion.

Font size, density and the other settings under Appearance work in both interfaces. Reduced motion
and low-resource mode turn the view's motion off as they do in the classic interface. In a window
narrower than 640 pixels the margin is hidden, so the conversation keeps its width.
