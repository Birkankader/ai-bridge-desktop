---
name: cc-gui-reporter
description: Status and triage report for AI Bridge: runs the read-only ignore/cc-gui-report.sh (git state and GitHub issues and PRs when gh is available), adds the desktop version and update-feed status, and turns it into a short prioritised report with suggested next actions; drafts replies but never posts them. Trigger on: status, report, triage, unanswered, unresolved bugs, check issues, check PRs, rapor, durum.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# cc-gui-reporter — Status and Triage Report

Collects the state of AI Bridge from one read-only script and turns it into a report the user can act on. The script
only reads: it writes no files, fetches nothing, and posts, comments, labels or closes nothing. (The skill name is historical;
it reports on AI Bridge.)

## Run the script

```bash
bash ./ignore/cc-gui-report.sh            # local, update feed and GitHub (when gh is installed and logged in)
bash ./ignore/cc-gui-report.sh --offline  # skip every network call
```

`ignore/` is not tracked by git, so the script exists only on the owner's machine. If `ignore/cc-gui-report.sh` is missing,
say that it is local-only and not part of the repository, and stop. Do not recreate it from memory, and do not edit it: it
belongs to the owner.

The script ends with exit code 0 even when a section is skipped. A `SKIPPED: …` line says why (offline, no `curl`, no `gh`,
`gh` not logged in); pass the reason on instead of treating it as an error. The GitHub repository defaults to
`Birkankader/ai-bridge`; `AI_BRIDGE_REPORT_REPO=<owner>/<name>` overrides it.

What it collects is in sections: **Local versions**, **Git**, **Update repository** and **GitHub**. It was written for the
JetBrains plugin, so two sections describe things that no longer exist: *Local versions* reads `gradle.properties`,
`backend/package.json` and the Gradle change notes (all gone, so it prints `unknown` or no entry), and *Update repository*
reads the retired plugin feed `https://birkankader.com/plugins/ai-bridge/release.json`. Ignore both, say that they are stale,
and fill the gap yourself with two read-only commands:

```bash
grep -m1 '^version' desktop/Cargo.toml   # the desktop version (in [workspace.package])
# the published version, notes and URLs (-L follows GitHub's redirect to its download host)
curl -fsSL --max-time 10 https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json
```

Tell the user the script needs updating (it is in `ignore/`, so that is theirs to do). The *Git* and *GitHub* sections are
unaffected.

## Read the output

Summarise each section in a few lines, then call out what needs attention:

- **Desktop version** — local (`desktop/Cargo.toml`) vs published (`latest.json`): equal, local newer (unreleased work), or
  published newer (the local tree is behind); `desktop/package.json` and `webview/package.json` differing from the Cargo
  version (`bash ./scripts/build.sh desktop-version --check`). A setup URL in the feed that does not end in 200
  (`curl -fsSIL`; see [/release-monitor](../release-monitor/SKILL.md)).
- **Git** — uncommitted changes, the branch, commits ahead of / behind `origin/main` (local refs only: say that numbers may
  be stale until the user runs `git fetch`), unreleased commits.
- **GitHub** — unanswered issues (no comments, or the last comment is not the owner's), open `bug`-labelled issues, open PRs
  and drafts, the latest releases. Desktop releases are published in `Birkankader/ai-bridge-releases`, not in the
  repository the script reads: list them read-only with `gh release list --repo Birkankader/ai-bridge-releases --limit 5`.

## Triage

End with three buckets, each item with its number or section and one line on why:

- **Now** — breaks users or a release: a feed entry whose setup is not served, a version mismatch, an open bug with a clear fix,
  an unanswered issue with a concrete question.
- **Next** — worth doing soon: open PRs waiting for review, unreleased commits to ship, stale branches.
- **Later** — everything else.

For unanswered issues you may **draft** a reply and show it to the user. Answer in the user's language. Bug reports follow the
template in `.github/ISSUE_TEMPLATE/bug-report.yml` (app version, OS, `claude --version`, an excerpt of `desktop.log`): when one
lacks them, the draft asks for those first.

## Boundaries

- Posting a comment, closing, labelling, assigning or merging anything needs the user's explicit approval **per item**. A
  general "go ahead" or "handle it" is not approval to post. Do not call `gh issue comment`, `gh pr review` or similar on your own.
- Do not push, tag or release from here; that is [/deploy](../deploy/SKILL.md) after [/precheck](../precheck/SKILL.md).
- Never print tokens or credentials, even if the environment has them.
