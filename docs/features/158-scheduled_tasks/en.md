# Scheduled tasks

A **Scheduled tasks** page, opened from the top of the session rail. A task is a prompt that runs
on a timer in a chat of its own: "every weekday at 09:00, look at the comments on my pull
requests and tell me what needs an answer". The built-in agent also gets tools to read your Jira
and Bitbucket, so such a task can do its work without you pasting anything.

## Where

The row **Scheduled tasks** under **New chat** in the session rail. The page belongs to no
project, and a window left on it comes back on it after a restart.

## Making a task

**New task**, then:

- **Name** and **What to do** (the prompt). Two examples fill both in for you: **Pull request
  comments** and **Missing worklogs**.
- **Repeats**: every day, every weekday, every week on a day, or every hour, at a time in your
  time zone.
- **Runs in**: a project folder, or **No project**, which is the app's folder for chats without a
  project.
- **May it change things?**
  - **Read only** (the default): the agent can read and search, ask you a question, and use the
    Jira and Bitbucket tools. It cannot edit files or run commands.
  - **Ask before changes**: an edit or a command shows its approval card and waits for you.
  - **Full access**: no cards.

A task is a repeating scheduled message with a name. Its first run starts a new chat in the
folder; every later run continues in that same chat, so the agent remembers what it told you
yesterday.

## The list

Every message you scheduled is listed, the ones you scheduled from inside a chat included; named
tasks come first. Each shows how it repeats, its next run, its folder, its mode, and what became
of its last run. **Run now**, **Pause** / **Resume**, **Edit**, **Open its chat** (once it has
run) and **Delete**.

## Editing a task

**Edit** on a task opens the same form, filled in. You can change the name, the prompt, how it
repeats and at what time, and whether it may change things; **Save** applies it.

- The task is changed **in place**: it keeps running in the same chat, so what the agent told you
  on earlier runs is still there. (Deleting a task and making it again starts a new chat.)
- The next run is worked out again from the new time.
- An emptied name takes the name away; the list then shows the start of the prompt.
- The **folder cannot be changed**: it is where the task's chat lives. For another folder, make a
  new task.
- A message scheduled **once** has no Edit here; it is edited in its own chat, where its time is
  picked.

## What to know

- A task runs **while the app is running**. No window needs to be open on its chat. A run that
  was due while the app was closed is recorded as missed, not sent late.
- When the chat needs you (an approval card, a question), it **waits there** until you open the
  chat.
- Three sends in a row that fail pause a task, and the list says so.
- There is no "last days of the month" schedule. Schedule the task daily and let the prompt decide,
  as the **Missing worklogs** example does.

## Jira and Bitbucket tools for the built-in agent

While Jira or Bitbucket is connected (Settings › Integrations), every built-in chat, scheduled or
not, has these tools. They use your own connection and token; the token never reaches the model.

| Tool | What it does |
|------|------|
| `jira_search` | Search with JQL, as you. |
| `jira_issue` | One issue with its description and comments. |
| `jira_worklogs` | Your own worklogs between two dates, and the seconds logged per day. |
| `jira_propose_worklog` | **Proposes** one worklog. Nothing is written to Jira. |
| `bitbucket_pull_requests` | Your open pull requests, as author or as reviewer. |
| `bitbucket_pull_request_activity` | One pull request's comments, approvals and updates. |

All of them only read, except the proposal, and they work in Read only mode. A delegated child
task does not have them.

### Worklogs wait for your yes

`jira_propose_worklog` leaves a draft in the app. On the **Board**'s Issues tab, **Worklogs
waiting for you** lists the drafts (issue, time, day, comment) with **Add to Jira** and
**Discard**. A worklog is written to Jira only by **Add to Jira**, exactly as it was proposed; if
Jira refuses it, it stays waiting and you see Jira's words. Drafts are kept in
`~/.ai-bridge/atlassian-work.json`. You can also log work yourself, without a chat, from an
issue's detail on the Board ([Logging work](../155-jira_issues_board/en.md#logging-work)).

## How it talks to the servers

Documented REST APIs: Jira `/rest/api/2/search`, `/issue/{key}`, `/issue/{key}/worklog` and
`/myself`; Bitbucket `/rest/api/1.0/dashboard/pull-requests` and
`.../pull-requests/{id}/activities`. A worklog is added with `POST /rest/api/2/issue/{key}/worklog`.

## Messages

`GET_ALL_SCHEDULED_MESSAGES` (and `SCHEDULE_MESSAGE` and `UPDATE_SCHEDULED_MESSAGE` now take a
`title`),
`GET_JIRA_WORKLOG_DRAFTS`, `CREATE_JIRA_WORKLOG`, `DELETE_JIRA_WORKLOG_DRAFT`; core in
`atlassian/agent_tools.rs`, `atlassian/work.rs` and `handlers/scheduled.rs`, page in
`webview/src/pages/ScheduledTasksPage/`.

## Not yet

- A monthly schedule.
- The tools for the other agents (Claude Code, OpenCode): only the built-in agent has them.
- Not run in the real app yet: that a task's first run starts its chat was read from the code, and
  the tools were tested against a local fake server.
