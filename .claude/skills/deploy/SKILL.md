---
name: deploy
description: Release AI Bridge Desktop through its own update feed (birkankader.com/apps/ai-bridge) with bash ./scripts/build.sh release-desktop in two runs: prepare (--notes) builds the signed installer, its .sig, the source zip and latest.json into the personel-website checkout and leaves them uncommitted; the user reviews them; publish (--publish) then commits and pushes exactly those files to the website's main branch, which triggers the site's build, and only on an explicit go-ahead. The website checkout path is confirmed with the user every time; this repository is never pushed unless the user asks. Trigger on: deploy, release, publish, ship a version, update feed, yayınla, sürüm çıkar.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# deploy — Release Through the AI Bridge Update Feed

AI Bridge Desktop ships from its own feed. `release-desktop` builds the signed Windows installer and the source zip, then
writes the release into the `personel-website` checkout under `public/apps/ai-bridge/`, and the website's own build serves
it at `https://birkankader.com/apps/ai-bridge/`. Installed apps poll `https://birkankader.com/apps/ai-bridge/latest.json`
and offer the update when its `version` is higher than theirs.

**The feed URL and the identifier `com.birkankader.ai-bridge.desktop` are public contracts.** Never move or rename either, and
never change the layout `release-desktop` writes (`latest.json` plus a `<ver>/` folder holding the setup, its `.sig` and the
source zip); installed apps would stop updating.

What `release-desktop` writes, under `<website-checkout>/public/apps/ai-bridge/`:

```
latest.json                                                    the feed (Tauri's static format)
beta/latest.json                                               the beta feed, only with --beta on both runs; the public latest.json stays as it is
<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe         the installer
<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe.sig     its update signature
<ver>/ai-bridge-desktop-<ver>-source.zip                       the AGPL corresponding source
```

A release is two runs of the same command, with the user's review between them:

| Run | Command | What it does |
|---|---|---|
| Prepare | `release-desktop <website-checkout> --notes <file>` | Builds, writes the folder and `latest.json` into the website checkout, **uncommitted**, and keeps `dist/release-<ver>.feed.json`, a byte copy of that `latest.json` (the record). Refuses a built `.sig` that does not carry `version:<ver>`. Changes no git state. |
| Publish | `release-desktop <website-checkout> --publish` | Publishes **exactly what the prepare run left**: no build, no `--notes` (it refuses `--notes`). Commits only that folder (the website's git hooks run), reads the commit back, and pushes the website's `main`. |

The publish run refuses, with the reason, unless all of these hold: the website's uncommitted changes are exactly the new
`public/apps/ai-bridge/<ver>/` (its setup, `.sig` and source zip) plus the added or changed `latest.json`, and nothing else
anywhere; `<ver>` and `latest.json`'s `version` are the version in `desktop/Cargo.toml`; the three staged files are
byte-identical (`cmp`) to this checkout's `dist/` files of that version, so what goes live is what this repository built; the
`.sig` carries `version:<ver>` in its signed comment; the staged `latest.json` is byte-identical to the record
`dist/release-<ver>.feed.json`, lists only this installer's platform, and has the url and signature the prepare run derives
(from the base URL, the version and the `.sig`); git hides no file under `public/apps/ai-bridge` (no assume-unchanged or
skip-worktree flag: a changed file of an older release would be committed without showing in `status`); and the website is on
`main`, level with `origin/main` after a fetch, with the right origin, and a push to that origin goes to exactly one URL, the
fetch URL (`git remote get-url --push --all origin`; a `remote.origin.pushurl` or a `url.<base>.pushInsteadOf` rule that sends
the push elsewhere is refused); `latest.json` has exactly the keys the prepare run writes (`version`, `notes` a string,
`pub_date` an RFC 3339 date-time, `platforms`), and the `.sig` carries exactly one `version:` field. After its commit, and
before the push, it checks that
the commit adds exactly the three files plus `latest.json` and that each is byte-identical to `dist/` (the feed to the record).
If a hook of the website changed anything, it undoes its own commit, says what differed, and pushes nothing. (It reads each
file back with `git cat-file blob <id>:<path>`; `git show` would fail on a website checkout with a long path on Windows. If git
itself fails to read one, or fails to list what the commit changes (`git diff`), the commit is undone the same way and the
message is git's own error, not a mismatch; if `git rev-list`, which shows that HEAD is exactly one commit on the parent,
fails, nothing is undone and the message is again git's own, not a hook blamed for it. Each of these reads goes through a
scratch folder made with `mktemp`: when that cannot be made (`TMPDIR` names a folder that is not there, or the disk is full)
git is not blamed either, and the message says "could not make a temp file: check TMPDIR"; the commit is undone, or kept,
exactly as for a git that failed.) The undo is a
compare-and-swap (`git update-ref HEAD <parent> <commit>`): if a commit landed in the website meanwhile, it leaves everything
as it is, says that the undo did not happen and names the commit it made. What it pushes is that verified commit as an
object (`<id>^{commit}:refs/heads/main`), never whatever HEAD has become and never the bare id: for the source of a refspec `git push`
matches branch names before object ids, so a branch named like the id (a website hook can make one) would have been pushed instead.
After the push it reads origin's `main` back (`git ls-remote origin refs/heads/main`); if that is not the verified commit it says
that origin holds another commit, names both ids and exits 1. A push to a remote cannot be undone, so it does nothing more, and neither do you: report both ids to the user and stop.

## One-time set-up (the user's, not yours)

The signing key is the user's. It never enters this repository, and you never read, print, copy or store it. If it is
missing, give the user these steps and wait:

1. Make the key pair, with the private key **outside the repository**:
   `pnpm -C desktop tauri signer generate -w <a path outside the repository>` (choose a password).
2. Copy `desktop/src-tauri/tauri.updater.conf.json.example` to `desktop/src-tauri/tauri.updater.conf.json` and paste the
   contents of the `.pub` file the command wrote into `pubkey`.
3. Commit `tauri.updater.conf.json` (a public key is public). Without that file the app builds with updates switched off,
   and `release-desktop` refuses.

For each release session the user sets `TAURI_SIGNING_PRIVATE_KEY` (the key text, or the path of its file; there is no `..._PATH` variant)
and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the shell the release runs from. Check only that the first is set
(`[ -n "$TAURI_SIGNING_PRIVATE_KEY" ]`); do not print either.

## Preconditions

1. [/precheck](../precheck/SKILL.md) was run on this tree and every check is PASS. If it was not, run it first. Any FAIL
   blocks the release.
2. **Confirm the website checkout path with the user, every time.** Ask for the path of the `Birkankader/personel-website`
   checkout (called `<website-checkout>` below), or repeat the path you intend to use and wait for a yes. Never guess a path,
   search the disk for one, or reuse a path from an earlier session or release. The prepare run refuses anything that is not a git
   checkout with a clean tree, and the publish run one whose `origin` is not `Birkankader/personel-website`.
3. **Check that the website checkout is not stale.** It was out of date once, and a stale `main` makes the publish push fail or
   publish over newer site changes:

   ```bash
   git -C <website-checkout> fetch origin main
   git -C <website-checkout> status -sb
   git -C <website-checkout> rev-parse HEAD origin/main
   ```

   `HEAD` and `origin/main` must be the same commit, on branch `main`. If the checkout is behind or on another branch, tell the
   user and stop: bringing it up to date is theirs (do not pull, reset, stash or clean the website repository yourself).
4. The version is bumped consistently (`[workspace.package] version` in `desktop/Cargo.toml`, copied by `desktop-version`
   into the two `package.json` files) and is greater than the published `latest.json` version.
5. This repository has **no untracked files** (`git ls-files --others --exclude-standard` prints nothing). `release-desktop`
   refuses while there are any, because the source zip would pack them.
6. A release notes file exists, outside this repository: `--notes <file>`. Its text becomes `notes` in `latest.json`; it must
   be non-empty and describe what a user sees.
7. `desktop/src-tauri/tauri.updater.conf.json` exists with a real public key, and the signing variables above are set.

## Step 1 — Prepare (changes nothing in production)

```bash
bash ./scripts/build.sh release-desktop <website-checkout> --notes <notes-file>
```

This builds the signed installer (`desktop-build`) and the source zip (`source-zip`), which takes a while (Rust 1.88 and Python
3, see [build](../build/SKILL.md)), then copies the setup, its `.sig` and the zip to `<website-checkout>/public/apps/ai-bridge/<ver>/`
and writes `latest.json`. It does no git write and says "Production has not changed".

Then show the result and stop:

```bash
git -C <website-checkout> status -- public/apps/ai-bridge
sha256sum <website-checkout>/public/apps/ai-bridge/<ver>/*
```

Report the version, the three file names with their SHA-256, and the `notes`, `pub_date` and `url` the feed will show (read
`latest.json`; the signature is a long base64 line, say only that it is present). Ask: "Publish?"

Between the two runs, change nothing: not the website checkout (it stays dirty with exactly these files; do not clean, stash or
commit it), not this repository's `dist/` (do not run `clear-cache`, `desktop-build` or `source-zip`; the record
`dist/release-<ver>.feed.json` lives there too), and not the version. The publish run compares the staged files with `dist/`
and `latest.json` with the record, and a mismatch refuses it. If the user wants the release changed, they
discard the staged files in the website themselves and you prepare again.

## Step 2 — Publish (only after an explicit "publish" in chat)

Only when the user has said, in this conversation, to publish **this version**:

```bash
bash ./scripts/build.sh release-desktop <website-checkout> --publish
```

No `--notes` and no build: the notes are already in the staged `latest.json`, and the script refuses `--notes` here. It checks
the staged release as described above, then that the website is on `main`, equal to `origin/main` (it runs
`git fetch origin main` itself), and has the right origin. It then commits only `public/apps/ai-bridge` ("AI Bridge desktop
`<ver>`") and pushes `main`, which triggers the website's build. If it refuses, report the reason and let the user fix it; do
not work around the checks (no force, no resetting, stashing or cleaning the website repository, no editing the staged
files, no clearing git's assume-unchanged or skip-worktree flags for the user, no editing the record, no copying files into
`dist/` to make the comparison pass). A refusal after the commit ("not the release that was prepared") means a git hook of the
website, or a change made while the run was going, altered the commit: report what it printed and leave the hook to the user. A refusal about the staged files means: prepare again, after
the user has discarded the staged files.

**The push failed after the commit was made.** The run commits first and pushes second, and a push that fails (origin refused it,
the network dropped) leaves the release commit in the website's `main`, not pushed. The run's output names it: git's own
`[main <id>] AI Bridge desktop <ver>` line, with the push's error after it. (A run that says the push **went through** but that
origin's `main` could not be read back, or holds another commit, is a different case: the push cannot be undone, so report both
ids and stop, as above.) A rerun cannot publish the commit, because the website has nothing uncommitted left: it fails with
"Nothing is prepared in the website". Do not rerun, and do not change the website yourself. Check the commit read-only
(`git -C <website-checkout> log --stat origin/main..HEAD`: exactly one commit, with the three files and `latest.json` and
nothing else), report the id and what the run printed, and let the user choose:

1. push it by hand, the way the script does: `git -C <website-checkout> push origin <id>^{commit}:refs/heads/main`; or
2. undo it with `git -C <website-checkout> reset --soft HEAD~1`, which leaves the release files staged exactly as the prepare run
   left them, and run the publish again.

Both are the user's call. Run the `reset` only after an explicit go-ahead in this conversation. The script does neither for them.

## Step 3 — Hand over

Tell the user the push happened and that nothing is live until the website's build finishes. Continue with
[/release-monitor](../release-monitor/SKILL.md) to watch for it.

## Never

- Push or tag **this** repository unless the user asks, and then ask where (which remote, which branch). Pushing and tagging
  stay with the user.
- Read, print, log, copy or store `TAURI_SIGNING_PRIVATE_KEY`, its password, or the key file, or put them (or a path to them
  that is not the user's) in any file in either repository.
- Reuse a version number with different files. The prepare run refuses a version whose folder is already in the website,
  and a different installer under a known version would break the signatures installed apps verify.
- Change anything between the two runs (the website checkout, `dist/`, the version), or pass `--notes` to `--publish`.
- Publish without the preceding explicit go-ahead, or on an earlier "yes" for another version.
- Edit the website's other files, or commit anything there outside `public/apps/ai-bridge`.
- Change the feed URL, the identifier or the `latest.json` layout.
- Use a website checkout path the user did not confirm in this session.
