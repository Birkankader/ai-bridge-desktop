# The Ledger view: a second interface you can switch on and off

The Ledger view draws the whole app a second way. A chat reads like a ledger: each record's number and
time stand in a margin beside a thin line, your message is a line of large type instead of a bubble,
and the agent's steps are rows that lead to their result with a dotted line. The colours are ivory and
graphite with one blue, kept for what is working. A question the agent asks you, such as a command to
approve, is drawn in reverse (an ivory card at night, a graphite one by day), so it stands out without
a colour. The Board, the Teams area and Settings follow the same rules.

Nothing moves and nothing is removed: every button, page, shortcut and setting is where it was. Only
the look changes, and the classic interface is exactly as before while the switch is off.

Last updated 2026-12-08.

## Turning it on and off

Settings › Appearance › Theme and text › **Ledger view**. The switch works at once in every window, and
it is on the same page in both interfaces, so you can always turn it off again from there.

The switch is saved for all projects, as `ledgerView` in `~/.ai-bridge/settings.js` (off by default). A
project's settings never turn it on or off.

## What you see

- **The margin.** In a built-in chat, each record of the conversation has its number in the chat's
  journal (`#0407`) and its time beside it. A row that is still working is drawn in blue. Chats of
  Claude Code, OpenCode and DeepSeek Harness show the time alone.
- **Your messages** are left aligned in larger type, with no bubble.
- **The agent's steps** are rows: what was done, a dotted line, and the file or command it was done
  on. A row that runs is blue, and a group of steps shows its count at the end of its line.
- **An approval** is a reversed card above the composer; its options are unchanged.
- **The composer** keeps its place and keys; the arc that runs along its edge during a turn is blue.
- **The Board**: column headings and issue keys in a monospaced face, flat cards, worklogs waiting for
  you in a reversed strip, and the gates of a pull request's readiness panel on one line that lights
  blue as far as it is open.
- **Teams, Agents and Skills**: the names of agents and skills in the monospaced face, as the file
  names they are.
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
