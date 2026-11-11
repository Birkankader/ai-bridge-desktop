# A chat and a pull request from an issue

The third and fourth parts of the Jira and Bitbucket board. From an issue on the
[board](../155-jira_issues_board/en.md) you can start a chat that already knows what the issue asks
for, on a branch named after it, and later open the Bitbucket pull request for that branch without
leaving the app.

## Start a chat from an issue

Open an issue on the board and click **Start a chat**.

1. **Project folder**: one of your project folders. The folder the window is in is chosen first.
2. **Put the folder on this branch**: on by default, with the name `feature/KEY-123-short-summary`
   made from the issue's key and summary (Turkish and accented letters become plain ones). You can
   change the name or untick the box.
   - When the branch does not exist it is made from where the folder is now (`git switch -c`).
   - When it exists the folder switches to it (`git switch`).
   - Changes you have not committed come along, as they do in a terminal. Nothing is discarded,
     and when git refuses a switch you read git's own words and the folder stays as it was.
3. **Start chat**: a new chat opens in that folder. Its message box holds the issue: key, title and
   address, type, priority and status, the branch, the description, and the **acceptance criteria**
   when your Jira has a field with that name. **Nothing is sent**: you read it, add to it, and send
   it yourself. This works with every agent, not only the built-in one.

The description and the criteria are the text Jira keeps (wiki markup as it was typed). A very long
description is cut at 16 KiB and says so.

The issue is read from Jira before the branch is touched, so a Jira that does not answer leaves
your folder alone.

## What the board remembers

The folder and the branch you started with are kept in `~/.ai-bridge/atlassian-work.json`, by
issue key. On the board:

- the card shows the branch, and once the branch has a pull request, its number and state
  (open, merged, declined);
- the issue's detail shows the folder and branch under **Work**, with **Start another chat**,
  **Open a pull request** and **Forget**. Forget only takes the record off the board: the folder
  and the branch stay.

If that file cannot be read, the board shows no started work and says so; the file is left as it
is until you start a chat from an issue, which first keeps the old file as
`atlassian-work.json.bad`.

## Open a pull request

In the issue's detail, **Open a pull request** (it needs the Bitbucket connection and a folder
that is a clone of a repository on your server).

- **Title**: `KEY-123: the issue's summary`. Change it as you like.
- **Into branch**: the repository's default branch, as Bitbucket names it.
- **Description**: type it, or click **Draft with the model**. The model reads the branch's
  commits and the start of its diff against the target and writes a short description. Nothing is
  sent to Bitbucket by this; the text lands in the box for you to edit. It uses your built-in
  agent's connection (its side model when it has one).
- **Reviewers**: type a name, pick from what Bitbucket finds.
- A branch that was **never pushed**, or has commits that are not pushed, is said so with a
  **Push** button. It is the Git panel's own push: your git, your credentials, never a force. A
  pull request cannot be opened for a branch Bitbucket does not have.
- A branch that already has an open pull request shows it, so you do not open a second one.

**Open pull request** creates it and shows its number with **Open in Bitbucket**. The board keeps
it with the issue.

## How it talks to the servers

Documented REST APIs only, with the tokens of your connections:

- the issue: `GET /rest/api/2/issue/{key}?expand=renderedFields,names` (`names` is how a custom
  field such as "Acceptance Criteria" is found by its name)
- the default branch: `GET /rest/api/1.0/projects/{p}/repos/{r}/default-branch`
  (`.../branches/default` on a server before 7.5)
- a branch's pull requests: `GET .../pull-requests?at=refs/heads/{branch}&direction=OUTGOING&state=ALL`
- reviewers: `GET /rest/api/1.0/users?filter=`
- the new pull request: `POST .../pull-requests`

The branch and the push are your own `git`, as in the Git panel. What is only read (the current
branch, the commits for the description) goes through the app's guarded git, which starts no
program a repository names.

## Messages

`START_JIRA_ISSUE_WORK`, `FORGET_JIRA_ISSUE_WORK`, `GET_BITBUCKET_PULL_REQUEST_DRAFT`,
`WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION`, `CREATE_BITBUCKET_PULL_REQUEST`, `GET_BITBUCKET_USERS`,
`GET_BITBUCKET_BRANCH_PULL_REQUESTS`; core in `atlassian/work.rs`, `atlassian/bitbucket.rs` and
`handlers/atlassian_work.rs`.

## Not yet

- A pull request from a fork, or into another repository.
- Bitbucket's default reviewers are not filled in for you.
- Checked only against a local fake server; not yet against real Data Center servers.
