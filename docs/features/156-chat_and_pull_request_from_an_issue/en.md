# A chat and a pull request from an issue

The third and fourth parts of the Jira and Bitbucket board. From an issue on the
[board](../155-jira_issues_board/en.md) you can start a chat that already knows what the issue asks
for, on a branch named after it, and later open the Bitbucket pull request for that branch without
leaving the app.

## Start a chat from an issue

Open an issue on the board and click **Start a chat**.

1. **Project or environment**: one of your project folders, or an environment of several folders
   you made in the session rail, listed as the rail lists them. The place the issue was started in
   before is chosen first, else the one the window is in. **New environment with several folders**
   opens the rail's New environment dialog with the chosen folder as its main one, and the
   environment you make there is chosen.
2. **Put the folder on this branch**: on by default, with the name `feature/KEY-123-short-summary`
   made from the issue's key and summary (Turkish and accented letters become plain ones). You can
   change the name or untick the box.
   - When the branch does not exist it is made from where the folder is now (`git switch -c`).
   - When it exists the folder switches to it (`git switch`).
   - Changes you have not committed come along, as they do in a terminal. Nothing is discarded,
     and when git refuses a switch you read git's own words and the folder stays as it was.
   - In an environment the box names its main folder, and **Also put these folders on the branch**
     lists its other folders, each ticked, with the branch it is on now. Every ticked folder must be
     a Git repository before any of them switches; when one refuses, its name comes with git's words
     and the folders before it stay on the branch.
3. **Start chat**: the folder goes onto the branch, then the model writes the task, and a new chat
   opens in that folder (in an environment, in the environment with all of its folders) and
   **starts at once** with it. This works with every agent, not only the
   built-in one.

The issue is read from Jira before the branch is touched, so a Jira that does not answer leaves
your folder alone.

### The task is written, not pasted

The chat does not get the issue copied into it. The model reads the issue (its facts, description,
acceptance criteria when your Jira has a field with that name, linked issues, sub-tasks, parent) and
its newest comments (at most 20, 32 KiB in all, a later comment being the one that changes a
request), and writes the first message in its own words, the way a developer briefs a colleague: one
line with the task, what is wrong or wanted, the expected behaviour, the exact error texts, values
and names the issue gives, the acceptance criteria, how to tell it is done, and open questions where
the issue is unclear. Greetings, signatures, Jira markup and repetition are left out, and nothing is
invented. It writes in the language the app is shown in (English or Turkish).

Under the model's words the app adds a footer of its own: the issue's key and address, the branch,
and where each copy of an attachment is on this computer.

The model is your built-in agent's connection, its side model first when it has one, as for a pull
request description. Pictures the profile accepts are shown to it too, so it can say what a
screenshot shows; a provider that refuses pictures is asked again without them. It has five minutes.

When the model cannot be asked (no built-in agent set up) or does not answer, the dialog says why
and offers **Try again** and **Start with the issue's text**, which starts the chat with the issue as
Jira keeps it (key, title, facts, description and criteria) and the same footer.

An embedding model does not do this part: it turns text into numbers for finding similar text and
writes nothing. In the chat, the built-in agent's `search_code` uses the embedding model, when your
profile names one, to find the code the task is about.

### Attachments

Every attachment of the issue (the first 30) is copied to
`~/.ai-bridge/jira-attachments/<KEY>/<id>-<name>`, from the address of your Jira connection only,
with its token. A copy of the right size is used again instead of downloaded again. A file over
25 MiB, or past 150 MiB for one issue, is not copied and is named with the reason. Copies not used
for 30 days are removed the next time an issue's attachments are copied.

The first message then carries:

- **pictures** (PNG, JPEG, GIF, WebP, known by their bytes): at most 4, 10 MiB each, 20 MiB in all,
  the ones the description or a comment shows inline (`!name.png!`) first. They are attached only
  when the chat's agent takes pictures (for the built-in agent, the profile's "The model accepts
  images"); the chat waits to know that before it sends.
- **text, PDF and office files** whose text the agent can read with the message: at most 10, by the
  built-in agent's own rules for an attached file.
- everything else (an archive, a binary, a picture past the limits) stays a copy the agent finds by
  the path the footer gives.

If the send is refused, the message and its attachments stay in the message box for you to send.

## What the board remembers

The folder and the branch you started with are kept in `~/.ai-bridge/atlassian-work.json`, by
issue key; in an environment also its id and the other folders put on the branch. On the board:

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
- an attachment's file: its own `content` address when that is on your Jira's address, else
  `GET /secure/attachment/{id}/{name}`, the address Jira serves every attachment at
- the default branch: `GET /rest/api/1.0/projects/{p}/repos/{r}/default-branch`
  (`.../branches/default` on a server before 7.5)
- a branch's pull requests: `GET .../pull-requests?at=refs/heads/{branch}&direction=OUTGOING&state=ALL`
- reviewers: `GET /rest/api/1.0/users?filter=`
- the new pull request: `POST .../pull-requests`

The branch and the push are your own `git`, as in the Git panel. What is only read (the current
branch, the commits for the description) goes through the app's guarded git, which starts no
program a repository names.

## Messages

`START_JIRA_ISSUE_WORK`, `WRITE_JIRA_ISSUE_PROMPT`, `FORGET_JIRA_ISSUE_WORK`,
`GET_BITBUCKET_PULL_REQUEST_DRAFT`, `WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION`,
`CREATE_BITBUCKET_PULL_REQUEST`, `GET_BITBUCKET_USERS`, `GET_BITBUCKET_BRANCH_PULL_REQUESTS`; core
in `atlassian/work.rs`, `atlassian/attachments.rs`, `atlassian/bitbucket.rs` and
`handlers/atlassian_work.rs`. The new chat sends its first message through the composer's own send
(`setPendingFirstMessage` in `composerEvents.ts`).

## Not yet

- A pull request from a fork, or into another repository.
- Bitbucket's default reviewers are not filled in for you.
- Checked only against a local fake server; not yet against real Data Center servers.
- The written task is not shown for review before the chat starts; it is the chat's first message,
  which can be edited and resent like any other.
