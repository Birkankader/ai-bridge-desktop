---
name: release-notes
description: Use when the user asks for release notes or a changelog entry. Reads the commits and merged changes since the last release and writes what changed for the people who use the software, grouped and in plain words.
argument-hint: "[from tag or commit] [to]"
---

# Release notes

Release notes tell a user what is different for them. They are not the commit log.

## 1. Find the range

- From: the argument, else the latest release tag (`git describe --tags --abbrev=0`, or `git tag --sort=-creatordate`). To: the argument, else `HEAD`.
- `git log <from>..<to> --no-merges` for the commits, with bodies. Add `--merges` or the host's list of merged pull requests when the project works through them.
- Read the diff of any commit whose message does not say what it does for a user.
- Look at the notes of earlier releases (`CHANGELOG.md`, the releases page, `docs/`) and follow their format, headings, language and tone.

## 2. Sort

Put each change under one heading, and leave empty headings out:

- **New**: something a user can now do.
- **Changed**: something that works differently, including changed defaults.
- **Fixed**: a defect that is gone, described by its symptom.
- **Removed or deprecated**, and **Security**, when they apply.
- **Upgrade notes**: anything the user must do, such as a migration, a renamed setting or a new requirement. Put this first when it exists.

Leave out what no user can notice: refactoring, tests, build and CI changes, dependency bumps without effect. Fold several commits for one feature into one line.

## 3. Write

- One line per change, from the user's side: "Exports no longer fail for files over 2 GB", not "fix buffer handling in exporter".
- Present tense, plain words, no internal names unless users know them. Add the issue or pull request reference the way earlier notes do.
- The most important change first under each heading.
- Do not promise what the diff does not do, and do not list a fix for something that was never released.

## 4. Check

Every line traces back to a commit in the range, and every user-visible commit in the range is covered. State the range you used, and list what you were not sure how to describe. Write the notes into the changelog file only if the user asked for that; otherwise show them.
