# One header row for every page

## What's new

**The pages that are not a chat share one header row.** Settings, Teams, Board, Scheduled tasks and the Guide
each drew their own row at the top, and they had drifted apart: the Guide and Scheduled tasks wrote their name
smaller than Settings, Settings wrote it over its centred column, and the tabs of Teams used a different size from
the Board's. They now draw the same row:

- the same height as the chat's top bar, with the same line under it, outside the page's scrolling area;
- the page's name in the type of the chat's title, starting where the chat's title starts, where the page has one
  to show;
- the page's tabs right after it on Teams (Teams, Agents, Skills) and on the Board (Issues, Pull requests);
- the button that shows the rail at its start while the rail is hidden, and on Windows the minimize, maximize
  and close buttons at its end; empty space in it moves the window.

## Good to know

- Settings writes its page's name at the start of the row now, like the other pages. Over its centred column the
  name never quite lined up with the settings below it on Windows, where the window buttons share the row.
- The Board's name is still not drawn, because its tabs say where you are; a screen reader reads it out.
- The Teams area still names the open tab in large type under the row.
- Related: [Board and Teams in the rail](../190-board_and_teams_in_the_rail/en.md).
