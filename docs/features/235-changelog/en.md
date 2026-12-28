# Changelog: written as you work, sent to Confluence

The **Changelog** tab of **Jira & PRs** keeps the changelog of a project. The app reads the project's Git history and
writes one entry for each development soon after it lands. When a release is made, you go through the entries, say
which ones go out, and send them to Confluence as one page.

## Starting

1. Open **Jira & PRs** in the sidebar and choose the **Changelog** tab (the command palette and the Guide have it too).
2. Pick the project, the **branch** your releases are made on and the **language** of the entries (Turkish or English).
3. Click **Start the changelog**.

From then on the app looks at that branch once a minute while it is open, also when the page is not. Each new
development gets an entry from the model of your active profile (its side model when it has one), which is shown the
commit's message, its diff and what the release already says. Files that hold secrets are left out of the diff.

The unreleased part and the newest release are written by themselves. For an older release, click
**Write … missing entries**.

## What counts as what

- **A development** is one commit of the branch. A merged pull request is one development, whatever it holds.
- **A release** is a commit of its own whose subject says so: `chore: version 1.4.0`, `chore(release): 1.4.0`,
  `Release v1.4.0`, `Sürüm 1.4.0`, `1.4.0`, `Merge branch 'release/1.4.0'` and the like. Its changelog is everything
  between it and the release before.
- If your release commits read in a way of their own, type it as **Release commit** in the tab's settings (the gear),
  with `{version}` where the version stands, such as `deploy {version}`.
- A development that was taken back before the release is marked as such; there is nothing to tell about it.

## Deciding

Each entry has three buttons:

| Button | What it does |
|------|------|
| **Send** | The entry goes on the page |
| **Don't send** | It stays out. Click a mark again to take it back |
| **Fix** | Say how it should read ("shorter, and say that it is off by default") and the model writes it again. The new words wait for your mark |

You can also type over an entry's text, change its kind (New, Improved, Fixed, Other) and remove an issue key from it.

The agent says when it would leave an entry out, and why: a refactoring, tests, or a repair of something nobody has
received yet. **Mark … as suggested** marks everything you have not decided on that way. Your own marks stay.

You need not wait for the release: entries can be marked as they come. A notification tells you when a new release
commit arrives.

## Sending

**Send to Confluence** opens once every entry of the release is marked. It shows the page as it will read, its title,
and, the first time, asks for the address of the Confluence page your releases go under. Nothing is written to
Confluence before you click the button there.

Each release is a page of its own under that page, with a heading for each kind and the issue keys as links to your
Jira. If you change something later, **Send again** updates the same page; a page deleted in Confluence is made again.

Confluence is connected in **Settings › Jira, Bitbucket & Office**, with an address and a personal access token (made
in Confluence behind your profile picture, on the page **Personal Access Tokens**). It is Confluence Data Center or
Server; Confluence Cloud is not supported.

## Good to know

- The app does not fetch by itself. If you follow a remote branch such as `origin/main`, the refresh button fetches it.
- Entries are kept in `~/.ai-bridge/changelog/`, one file a repository, never in the project. The worktrees of a
  repository share its changelog; another clone of it has its own.
- An entry survives a rebase: it is found again by the commit's author, date and subject.
- An entry that cannot be written says why and has **Try again**.
- Turn **Write entries by itself** off in the tab's settings to stop. What was written stays.

See also [Jira and Bitbucket connections](../154-jira_and_bitbucket_connections/en.md).
