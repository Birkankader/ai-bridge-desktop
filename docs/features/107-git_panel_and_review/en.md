# Git panel and a review that does not block

## Git panel

**Git** is a view of the **Changes** tab, the first of the panels beside the chat ([it had a tab of its own before](../243-project_summary_and_explaining_your_own_change/en.md)). Open the panels with their button at the end of the top bar and pick **Git** there, press **Commit** in the summary beside the chat, or type "Git" in the command palette (`Ctrl+K`). While the panels are docked at the foot of the chat, **Changes** is in the top bar's ⋮ menu too.

It shows your working tree's changes. Staged and unstaged files are listed apart, and selecting one shows its diff: under the list at the side of the chat, beside the list once the panel is wide enough or docked at the foot. From there you can:

- stage and unstage files
- write a commit message, or have the model draft one
- commit and push
- open a pull request

The panel acts only on what you click. The agent does not drive it, and it follows your repository's hooks and credentials as `git` does.

## A review that does not block

The review no longer covers the chat, so you can keep reading and writing while it is open. It shows changes **By turn** or for the whole **Working tree**.

## What to keep in mind

- A push or a hook suite can take minutes. The panel waits for it and shows Git's own message when it fails.
- A commit message the model drafts is a suggestion in the box. Nothing is committed until you press Commit.
