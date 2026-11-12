---
name: resolve-conflicts
description: Use when a merge, rebase, cherry-pick or stash pop stopped on conflicts, or the user asks to bring a branch up to date. Resolves each conflict from what both sides meant, keeps both sides' work and verifies the result builds and passes its tests.
---

# Resolve conflicts

A conflict is two changes to the same place. The resolution keeps the intent of both. Picking one side wholesale throws the other side's work away.

## 1. See where you are

- `git status` names the operation in progress (merge, rebase, cherry-pick, revert) and the files in conflict.
- Note which side is which. In a merge, "ours" is the branch you are on and "theirs" is the one coming in. In a rebase it is the other way round: "ours" is the branch you rebase onto and "theirs" is your own commit being replayed.
- If there are many conflicts, or files you do not understand, say so before you start. `git merge --abort` or `git rebase --abort` returns to the state before; offer it rather than guessing.

## 2. Understand both sides

For each file in conflict:

- Read the whole file, not only the marked region.
- Find out what each side did and why: `git log --merge -p -- <file>`, or `git diff` of each side against the common ancestor (`git show :1:<file>` is the ancestor, `:2:` ours, `:3:` theirs).
- Decide what the code must do when both changes are in effect.

## 3. Resolve

- Write the result that carries out both intents. When one side renamed or moved something the other side edited, apply the edit to the new name or place.
- Remove every conflict marker. Search the tree for `<<<<<<<`, `=======` and `>>>>>>>` afterwards.
- Do not regenerate lock files and generated files by hand: take one side, then run the tool that writes them.
- A file deleted on one side and changed on the other needs a decision about where the change goes now. Ask if it is not clear.
- When the two intents really contradict each other, stop and ask the user. Do not choose for them.

Also look at what merged without a conflict: a function one side renamed and the other side newly calls compiles on neither side's tests alone.

## 4. Verify, then continue

- Build and run the tests before you mark anything resolved.
- `git add` the resolved files, then `git merge --continue`, `git rebase --continue` or the matching command. In a rebase, repeat for each commit that stops.
- Never use `git push --force` on a shared branch. After a rebase of a branch that is already pushed, tell the user that a force push with `--force-with-lease` is needed, and leave it to them.

Report each file with how you resolved it and why, the test result, and anything you were unsure about.
