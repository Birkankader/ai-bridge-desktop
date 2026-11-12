---
name: commit
description: Use when the user asks to commit their work. Reads the real changes, groups them into commits that each do one thing, and writes messages in the style this repository already uses. Never pushes.
argument-hint: "[what to commit, or a note for the message]"
---

# Commit

Commit only when the user asked for it, and only what they asked for.

## 1. Look

- `git status` for what is staged, unstaged and untracked, and which branch you are on.
- `git diff` and `git diff --staged` for the content. Read all of it: the message must describe what the diff does, not what the conversation intended.
- `git log -n 15 --oneline`, and one or two full messages, for the style: prefixes such as `fix:` or `feat(scope):`, tense, language, line length, issue references, trailers.

## 2. Decide what goes in

- If something is already staged, the user chose it: commit that and leave the rest alone, unless they said otherwise.
- If nothing is staged, stage the files that belong to the work the user described, by name. Avoid `git add -A` and `git add .`: they pick up whatever else is lying in the tree.
- Leave out, and mention, anything that looks unintended: secrets and `.env` files, credentials, large binaries, build output, editor files, debug prints, unrelated edits.
- When the changes do two unrelated things, make two commits. Keep a change and its tests together.
- On the default branch of a shared repository, say so and ask whether to commit there or on a new branch.

## 3. Write the message

- Subject: what the commit does, in the repository's style, about 50 to 72 characters, no full stop.
- Body, when the subject is not enough: why the change was needed and what a reader could not see from the diff, wrapped at 72 characters. No list of file names; the diff has those.
- Follow the repository's conventions exactly, including the language of earlier messages. Add a trailer or a sign-off only where the history shows the project uses one.

## 4. Commit and check

- Commit. If a hook fails, read its output and fix the cause; do not skip hooks with `--no-verify`, and make a new commit rather than amending one you did not just create.
- Run `git status` and `git log -n 1 --stat` and confirm that the commit holds what you meant and nothing else.

Do not push, do not rewrite commits that exist, and do not change Git configuration. Report the hash, the subject, the files committed and what was left in the tree.
