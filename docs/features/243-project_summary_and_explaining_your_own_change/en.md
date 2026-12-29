# A summary beside the chat, and your own change explained

Git was there before, behind a button few people found. Now what the project waits for stands beside the chat, and a
development can be explained before it has a pull request.

## The summary beside the chat

In a Git project a narrow column stands at the side of the chat:

| Section | What it says |
|------|------|
| **Changes** | How many files changed and by how many lines, and one button for the step that comes next: see the conflicts, **Commit**, **Push** or **Create PR**. Beside it **Review** and **Explain** |
| **Project** | The folder, its branch, and how far the branch is ahead of the main branch or behind it. In an environment of several folders, the others with their branches too |
| **Outputs** | The documents the agent wrote on the canvas |
| **Running** | The commands the agent left running, with their output and a stop button, and the subtasks at work |

A section with nothing to say is not drawn, so in a clean project the column is short.

- **Close it and it stays closed**, in every window and after a restart. The button beside the panels button in the top
  bar brings it back.
- **In a narrow window it does not open by itself.** The button shows it over the chat then, and Escape puts it away.
- **It gives way to the panels.** What you open from it (the changes, a document, the files) opens in the side panel,
  which takes its place; close the panel and the summary is back.
- Pushing is one click because it changes nothing here. Commit opens the Git view with the message box ready, and Create PR
  opens it with the pull request's form: nothing is committed or opened before you have seen it.

**Under the message box** a line names the folder and the branch the chat works in, whatever else is open. A click on the
folder opens the files, one on the branch opens the changes.

## Git is in the Changes tab

The panels had a tab for the conversation's changes and another for Git, which showed the same files. Now there is one,
**Changes**, with four views in one row: **Conversation**, **By turn**, **Git** (stage, commit, push, pull request, review)
and **History**. In a chat that has changed nothing yet it opens on Git.

## Explain a development that has no pull request

**Explain** in the summary, or in the Git view, opens the page a pull request's explanation has
([Understand a change somebody else made](../236-explain_a_pull_request/en.md)): the overview, what to know first, the path
through the code, decisions and risks, and a short quiz. It is there for the change your agent made and you have to answer
for, and to save as a file for colleagues before you ask them for a review.

- **What is explained** is everything since the branch left the main one: its commits, what is not committed yet and new
  files. You can choose **Only what is not committed** instead.
- **The branch it is compared with** is found by the app. When it is another one, pick it from the list.
- **You can go on working.** A copy is taken when you press Explain and the agent reads that copy. Your files, your index
  and your branches are not touched, and nothing is committed.
- **When the files change afterwards** the page says so and offers **Explain again**.
- **Secrets are not read.** Files whose names say they hold secrets (`.env`, keys) and the ones you closed to the agent are
  neither in the diff the model gets nor in the copy, and the page names them. Neither is a file over 8 MB.

Explanations stay on this computer, in `~/.ai-bridge/change-explanations/`, one a branch of a folder, the newest 200.
Nothing is explained unless you ask, and it uses tokens as a chat does.

## Good to know

- The summary reads Git with the read-only `git` the app uses elsewhere. It never fetches, so "behind" is what your last
  fetch knew.
- Line counts of new files are left out for very many or very large ones; the number then ends with "…".
- On Windows a one-line edit in a repository with `core.autocrlf` could look like a change of the whole file in the app's
  Git views. It no longer does.
- A single commit, or the changes of one chat alone, cannot be explained yet.
