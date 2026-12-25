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

- **Name** and **What to do** (the prompt). Three examples fill both in for you: **Yesterday's
  changes**, **Pull request comments** and **Missing worklogs**. An example asks before it replaces
  words of your own.
- **Repeats**: every day, every weekday, every week on a day, or every hour, at a time in your
  time zone.
- **Runs in**: a project folder, or **No project**, which is the app's folder for chats without a
  project.
- **May it change things?**
  - **Read only** (the default): the agent can read and search, ask you a question, and use the
    Jira and Bitbucket tools. It cannot edit files or run commands.
  - **Ask before changes**: an edit or a command shows its approval card and waits for you.
  - **Bypass permissions**: no cards.

A form you have not finished is kept while the window is open: look something up in a chat, come
back, and what you typed is still there, with the folder it was for. **Cancel** drops it. An edit you
have not saved is kept the same way, and **Save** changes only what you changed in it: a time you
changed from the task's own chat meanwhile stays.

A task is a repeating scheduled message with a name. Its first run starts a new chat in the
folder; every later run continues in that same chat, so the agent remembers what it told you
yesterday.

## The list

Every message you scheduled is listed, the ones you scheduled from inside a chat included; named
tasks come first. Each shows how it repeats, its next run, its folder, its mode, and what became
of its last run. **Run now**, **Pause** / **Resume**, **Edit**, **Open its chat** (once it has
run) and **Delete**. Delete asks first, and the question starts on Cancel, so a stray Enter keeps
the task; its chat and what earlier runs wrote stay either way.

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

While Jira or Bitbucket is connected (Settings › Jira, Bitbucket & Office), every built-in chat, scheduled or
not, has these tools. They use your own connection and token; the token never reaches the model.

Since 2026-11-26 the model's tool list carries two tools in their place, `atlassian_tools` and
`atlassian_run`, so the thirty-odd Jira and Bitbucket tools no longer take room in every request.
`atlassian_tools` names them all and, searched with words ("log work", "comments on a pull
request"), shows a tool's parameters; `atlassian_run` calls one. Nothing else changes: a call
through `atlassian_run` is the tool it names, with the same card, the same "allow for this chat"
and the same name in the chat and in **Look at a turn step by step**, and a model that calls a
tool by its own name, as older chats did, still gets it. A call with a wrong or missing argument
is answered with the tool's parameters, so the model can put it right in one more step.

| Tool | What it does |
|------|------|
| `jira_search` | Search with JQL, as you. |
| `jira_issue` | One issue with its description, comments, links to other issues (each with its id), parent and sub-tasks. |
| `jira_worklogs` | Your own worklogs between two dates, and the seconds logged per day. |
| `jira_propose_worklog` | **Proposes** one worklog. Nothing is written to Jira. |
| `bitbucket_pull_requests` | Your open pull requests, as author or as reviewer. |
| `bitbucket_pull_request_activity` | One pull request's comments, approvals and updates. |
| `jira_projects`, `jira_create_fields` | The projects you can see; an issue type's fields and which are required. |
| `jira_transitions`, `jira_issue_worklogs` | An issue's transitions now; every worklog of an issue with its id. |
| `jira_link_types` | The kinds of link between issues, with the words each side shows (`is parent of` / `is child of`). |
| `bitbucket_pull_request`, `bitbucket_pull_request_diff` | One pull request with its `version` and Bitbucket's merge check; its diff with line numbers. |
| `bitbucket_repositories`, `bitbucket_branches` | Repositories of a project or by name; a repository's branches. |

These read, and so does the proposal (it writes nothing to Jira). They work in Read only mode.

### Changes ask on a card

These change Jira or Bitbucket. Each call shows a card first (in every mode, Bypass permissions included)
with the server, what it acts on (`PRJ-7`, `PRJ/app #12`) and exactly what will be sent. Nothing
is sent before you answer, and nothing when you decline.

| Tool | What it does |
|------|------|
| `jira_create_issue`, `jira_update_issue`, `jira_delete_issue` | Create an issue, change its fields (Jira's `fields` and `update` shapes), delete it. |
| `jira_add_comment`, `jira_update_comment`, `jira_delete_comment` | An issue's comments. |
| `jira_transition_issue` | Move an issue with one of its transitions, with the fields its screen asks for. |
| `jira_add_worklog`, `jira_delete_worklog` | Log work now, or delete a worklog. |
| `jira_link_issues`, `jira_delete_issue_link` | Link two issues as Jira shows it (`PRJ-5` *is child of* `PRJ-1`), optionally in place of an old link, which is deleted once the new one is there; or remove a link. |
| `bitbucket_create_pull_request`, `bitbucket_update_pull_request` | Open a pull request; change its title, description or reviewers. |
| `bitbucket_merge_pull_request`, `bitbucket_decline_pull_request` | Merge or decline one. |
| `bitbucket_add_comment`, `bitbucket_update_comment`, `bitbucket_delete_comment` | Its comments: on the whole, on a file or a line of its diff, or as a reply. |
| `bitbucket_set_review_status` | Your verdict: approved, needs work, or taken back. |

- A create or a change may be allowed **for this chat** on its card; the next call of that tool then
  goes without one. A delete, a merge, a decline and a link that replaces another are asked
  **every time**.
- A Bitbucket change names the pull request's or comment's `version`; one the server has moved past
  is refused, so a change made meanwhile is not overwritten.
- They are refused in Read only (plan) mode. A subagent has none of these tools.
- While a goal works with nobody at the computer, a change waits on its card like any other.

### Worklogs wait for your yes

`jira_propose_worklog` leaves a draft in the app. On the **Issues** tab of **Jira & PRs** (in the
session rail), **Worklogs waiting for you** lists the drafts (issue, time, day, comment) with
**Add to Jira** and **Discard**. A worklog is written to Jira only by **Add to Jira**, exactly as
it was proposed; if Jira refuses it, it stays waiting and you see Jira's words. Drafts are kept in
`~/.ai-bridge/atlassian-work.json`. You can also log work yourself, without a chat, from an
issue's detail there ([Logging work](../155-jira_issues_board/en.md#logging-work)).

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
