# Jira issues board

The second part of the Jira and Bitbucket board: the Board, a page that shows your Jira Data Center
issues in columns. In the app it is called **Jira & PRs**. Move a card to change its status in Jira,
and open a card to read the issue.
It uses the Jira connection from [Jira and Bitbucket connections](../154-jira_and_bitbucket_connections/en.md).
Starting a chat from an issue, opening pull requests and reviewing them come in the next parts.

## Where

- The session rail, under New chat: **Jira & PRs**. It opens on its **Issues** tab.
- The command palette (Ctrl+K): **Jira & PRs**. Typing `jira`, `board` or `sprint` finds it too.

The board belongs to no project, like Settings and Subagents & skills. It opens with no folder open,
and a window left on it comes back on it after a restart. With no Jira address or no token saved, the
page says what is missing and has a button to **Settings › Jira, Bitbucket & Office**.

## Which issues

By default the board searches for your unresolved issues, the most recently changed first:

```
assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC
```

Type your own JQL in the **JQL** field and press Enter (leaving the field saves it too). **Use the
default** goes back to the query above. The board loads 50 issues at a time; **Load more** brings
the next 50, and the field says how many of the total are shown.

### Saved queries

The control in the JQL field's frame opens your saved queries. **Save this query** keeps the
current JQL under a name; saving under a name that exists replaces that query, and the menu says
so before you click. Choosing a saved query makes it the board's query, the one in use is marked,
and each can be deleted after a second click that confirms it. Up to 50 are kept, in the order you
saved them.

### A board's own issues, and its sprint

A Jira Software board is more than columns: it has its own issues, and a Scrum board shows one
sprint. To see what your team's board shows:

1. Pick your team's board under **Columns**.
2. Set the source beside it to **The board** instead of **My query**.

The board then shows:

- **The active sprint's issues**, when the board has one: everybody's, not only yours (the default
  question is not applied here, a sprint is the team's). A strip under the toolbar names the
  sprint, its goal, when it ends and how many issues it holds. A board with several active sprints
  lets you pick which.
- **Every issue of the board**, when it has no active sprint (a Kanban board, or between sprints),
  and a line says so.

**Only mine**, beside the source, narrows what the board shows to the issues assigned to you
(`assignee = currentUser()` is put in front of the board's request). It stays on when you pick
another board, so every board opens on your own part of it, and it is shown only while the source
is **The board**: your query already says whose issues it finds.

The JQL field stays and narrows what the board shows further; leave it empty for all of it (or all
of yours). With **Only mine** on, the request is `assignee = currentUser() AND (<your JQL>)`, and an
`ORDER BY` of your JQL stays at its end. Without a board chosen, **The board** cannot be picked, and
clearing the board goes back to **My query**.

The requests are Jira Software's documented Agile REST API:
`GET /rest/agile/1.0/board/{id}/sprint?state=active`,
`GET /rest/agile/1.0/board/{id}/sprint/{sprintId}/issue` and `GET /rest/agile/1.0/board/{id}/issue`.

## Which columns

- **By status category** (the default): three columns, To Do, In Progress and Done. Every Jira
  status belongs to one of these.
- **A Jira Software board**: pick it under **Columns**, and the board uses that board's columns
  and the statuses each one holds. An issue whose status is in none of its columns goes into a
  last column, **Not on this board**, so the board never hides an issue your query found.

The picker lists every board you can see, sorted as Jira sends them, and its search box narrows
them by name. Jira gives 50 boards a page, so the app asks for one page after another until Jira
says the last one came, up to 2,000 boards.

The query, the board, the source, the picked sprint, **Only mine** and the saved queries are kept
with your Jira connection in `~/.ai-bridge/atlassian.json` (`jira.jql`, `jira.boardId`,
`jira.issueSource`, `jira.sprintId`, `jira.onlyMine`, `jira.queries`). They stay when you change the server's address.

## Moving an issue

- **Drag a card** to another column. The board asks Jira which transitions the issue can make now
  and picks the one that leads into that column. If several do (two workflows into one column),
  you choose from a short menu. If none does, the board says so and nothing changes.
- **From the keyboard**: each card has a **⋯** button (Move) that lists every transition the issue
  can make now.
- **In the issue's detail**: the **Move to** buttons.

A transition goes to Jira as it is (`POST /rest/api/2/issue/{key}/transitions`), and the board then
asks Jira again where the issue is. When a transition's screen asks for a field (a resolution, say),
the menu says so (`asks for Resolution`). The board does not fill in those fields yet. If Jira
refuses, its own words are shown, and **Open in Jira** in the issue's detail lets you finish it there.

## An issue's detail

Click a card to open it: status, type, priority, assignee, reporter, labels, when it was last
updated, its description and comments, the transitions it can make, and **Open in Jira**, which
opens the issue's page in your browser. The description and comments are shown as the plain text
Jira keeps them in (wiki markup as it was typed). They are never shown as the server's HTML.

## Logging work

An issue's detail has a **Work log** section: every worklog of the issue, newest first (who, how
long, which day, and what they wrote), its count, and the issue's time tracking when Jira keeps it
(**Logged**, **Remaining**, **Estimate**).

To log work on the issue:

1. Click **Log work**.
2. Type the **time spent** the way Jira writes it: a whole number and `w`, `d`, `h` or `m`, up to four
   parts (`2h`, `1h 30m`, `45m`, `1d`). The field says so while what you typed is not in that form,
   and **Add to Jira** stays off until it is.
3. Pick the **date** you worked on. It is today, in your own time zone, unless you change it.
4. Optionally write a **work description**.
5. Click **Add to Jira** (or press Enter in the time field).

Nothing reaches Jira before that click, and the click is one request. Jira adjusts the issue's
remaining estimate itself, as its own Log work does by default. The list and the time tracking are
then read from Jira again, so what you see is what Jira kept. If Jira refuses (no permission to log
work on the issue, time tracking turned off), its own words are shown and what you typed stays.

The day goes to Jira as noon UTC on that day, so it is the same day in every time zone a team is
likely to be in; the time of day is not asked for. A worklog is changed or removed on the issue's
page in Jira (**Open in Jira**). Worklogs a chat proposed are still added from **Worklogs waiting
for you** above the columns ([Scheduled tasks](../158-scheduled_tasks/en.md)).

## How it talks to Jira

Only Jira's documented REST APIs are used, through the same connection and token as the
connection test:

- issues: `GET /rest/api/2/search` (the JQL goes as a query value)
- one issue: `GET /rest/api/2/issue/{key}?expand=renderedFields`
- its transitions: `GET /rest/api/2/issue/{key}/transitions?expand=transitions.fields`
- a move: `POST /rest/api/2/issue/{key}/transitions`, with `X-Atlassian-Token: no-check`
- boards and their columns: `GET /rest/agile/1.0/board`, `GET /rest/agile/1.0/board/{id}/configuration`
- an issue's worklogs: `GET /rest/api/2/issue/{key}/worklog`; logging work:
  `POST /rest/api/2/issue/{key}/worklog` with `timeSpent`, `started` and the optional `comment`

An issue key is checked (`PRJ-123`) before it goes into an address, and what Jira answers reaches the
page as Jira sent it.

## Messages

`UPDATE_JIRA_BOARD_VIEW`, `GET_JIRA_ISSUES`, `GET_JIRA_ISSUE`, `GET_JIRA_TRANSITIONS`,
`TRANSITION_JIRA_ISSUE`, `GET_JIRA_BOARDS`, `GET_JIRA_BOARD_CONFIGURATION`, `GET_JIRA_WORKLOGS`,
`CREATE_JIRA_WORKLOG` (without `id`: the worklog you typed; with `id`: one a chat proposed)
(`webview/src/shared/message-type.ts`); core in `desktop/crates/ai-bridge-core/src/atlassian/jira.rs`,
page in `webview/src/pages/BoardPage/`.

## Not yet

- Filling in the fields a transition's screen asks for.
- Ordering cards within a column (Jira's rank) and swimlanes.
- Starting a chat from an issue, opening and reviewing pull requests: the next parts.
- Checked only against a local fake server; not yet against a real Data Center server.
