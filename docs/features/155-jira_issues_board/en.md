# Jira issues board

The second part of the Jira and Bitbucket board: a **Board** page that shows your Jira Data Center
issues in columns. Move a card to change its status in Jira, and open a card to read the issue.
It uses the Jira connection from [Jira and Bitbucket connections](../154-jira_and_bitbucket_connections/en.md).
Starting a chat from an issue, opening pull requests and reviewing them come in the next parts.

## Where

- The user menu at the foot of the session rail: **Board**.
- The command palette (Ctrl+K): **Open the Jira board**.

The board belongs to no project, like Settings and Teams. It opens with no folder open, and a
window left on it comes back on it after a restart. With no Jira address or no token saved, the
page says what is missing and has a button to **Settings › Integrations**.

## Which issues

By default the board searches for your unresolved issues, the most recently changed first:

```
assignee = currentUser() AND resolution = Unresolved ORDER BY updated DESC
```

Type your own JQL in the **JQL** field and press Enter (leaving the field saves it too). **Use the
default** goes back to the query above. The board loads 50 issues at a time; **Load more** brings
the next 50, and the line above the columns says how many of the total are shown.

## Which columns

- **By status category** (the default): three columns, To Do, In Progress and Done. Every Jira
  status belongs to one of these.
- **A Jira Software board**: pick it under **Columns**, and the board uses that board's columns
  and the statuses each one holds. An issue whose status is in none of its columns goes into a
  last column, **Not on this board**, so the board never hides an issue your query found.

The query and the board are saved with your Jira connection in `~/.ai-bridge/atlassian.json`
(`jira.jql`, `jira.boardId`). They stay when you change the server's address.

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

## How it talks to Jira

Only Jira's documented REST APIs are used, through the same connection and token as the
connection test:

- issues: `GET /rest/api/2/search` (the JQL goes as a query value)
- one issue: `GET /rest/api/2/issue/{key}?expand=renderedFields`
- its transitions: `GET /rest/api/2/issue/{key}/transitions?expand=transitions.fields`
- a move: `POST /rest/api/2/issue/{key}/transitions`, with `X-Atlassian-Token: no-check`
- boards and their columns: `GET /rest/agile/1.0/board`, `GET /rest/agile/1.0/board/{id}/configuration`

An issue key is checked (`PRJ-123`) before it goes into an address, and what Jira answers reaches the
page as Jira sent it.

## Messages

`UPDATE_JIRA_BOARD_VIEW`, `GET_JIRA_ISSUES`, `GET_JIRA_ISSUE`, `GET_JIRA_TRANSITIONS`,
`TRANSITION_JIRA_ISSUE`, `GET_JIRA_BOARDS`, `GET_JIRA_BOARD_CONFIGURATION`
(`webview/src/shared/message-type.ts`); core in `desktop/crates/ai-bridge-core/src/atlassian/jira.rs`,
page in `webview/src/pages/BoardPage/`.

## Not yet

- Filling in the fields a transition's screen asks for.
- Ordering cards within a column (Jira's rank) and swimlanes.
- Starting a chat from an issue, opening and reviewing pull requests: the next parts.
- Checked only against a local fake server; not yet against a real Data Center server.
