# The history of a branch in the Git panel

**History** stands beside **Git** in the **Changes** tab of the panels ([how the tab is laid out](../243-project_summary_and_explaining_your_own_change/en.md)).

History lists the commits of the branch you are on, newest first, each with who made it, when, and the branches and tags that
point at it. The lines beside the list show where a branch was merged in. **Show older commits** goes further back.

Click a commit to read its whole message and what it changed, file by file. For a merge you see what the merge brought in. A commit
with more than three files starts with its files closed; click one to open it.

It only reads. Nothing here moves a branch, and there is no checkout, reset or revert. It shows what `git log` and `git show` show
in a terminal.
