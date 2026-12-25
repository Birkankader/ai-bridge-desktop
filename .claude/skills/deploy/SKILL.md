---
name: deploy
description: Release AI Bridge Desktop through its own update feed on GitHub Releases (Birkankader/ai-bridge-releases) with bash ./scripts/build.sh release-desktop in two runs: prepare (--notes) builds the signed installer and its .sig, for no organization, and writes the link to its source and the feed only into dist/, uploading nothing; the user reviews dist/; publish (--publish) then creates release v<ver> as a draft with exactly those files, reads every asset back, publishes it (stable marked Latest; a beta as a prerelease plus the beta release's latest.json) and reads the public feed back, and only on an explicit go-ahead. This repository is never pushed unless the user asks. Trigger on: deploy, release, publish, ship a version, update feed, yayınla, sürüm çıkar.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# deploy — Release Through the AI Bridge Update Feed

AI Bridge Desktop ships from its own feed on GitHub Releases. `release-desktop` builds the signed Windows installer and
publishes it as a release of the public repository `Birkankader/ai-bridge-releases`, which holds only release assets. The
AGPL corresponding source is the commit it was built from, in this public repository, which the release links to. A release
carries nothing of `desktop/organization/`: it is built with `AI_BRIDGE_ORGANIZATION=none` and checked for it.
Installed apps poll `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`, the
`latest.json` of the release GitHub marks Latest, and offer the update when its `version` is higher than theirs. An app on
the beta channel also reads `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json`, the
`latest.json` of the prerelease tagged `beta`, and offers the newer of the two.

**The feed URLs, the repository `Birkankader/ai-bridge-releases`, the `beta` release and the identifier
`com.birkankader.ai-bridge.desktop` are public contracts.** Never move or rename any of them, and never change what a release
holds (the tag `v<ver>`, the asset names below, the `latest.json` layout); installed apps would stop updating.

What a release is, in `Birkankader/ai-bridge-releases`:

```
release v<ver>     title "AI Bridge <ver>", body = the release notes and the link to the source
  ai-bridge-desktop-<ver>-windows-<arch>-setup.exe         the installer
  ai-bridge-desktop-<ver>-windows-<arch>-setup.exe.sig     its update signature
  ai-bridge-desktop-<ver>-source.txt                       the link to the AGPL corresponding source
  latest.json                                              the feed (Tauri's static format), stable releases only
release beta       a prerelease, created by the first beta publish
  latest.json                                              the beta feed, replaced at every beta
```

The `url` in a feed is `https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/<setup>`. A stable release
is marked Latest, which moves the stable feed. A beta is a prerelease `v<ver>` with the setup, its `.sig` and the source link only,
never marked Latest; its feed is the `beta` release's `latest.json`. A tag is never reused or replaced, so a beta reaches
stable only as a new version.

A release is two runs of the same command, with the user's review between them:

| Run | Command | What it does |
|---|---|---|
| Prepare | `release-desktop --notes <file>` (a beta: `--beta` too) | Checks, builds, and writes the feed **only into `dist/`**: `dist/release-<ver>.feed.json` (a beta: `dist/release-<ver>.beta.feed.json`), the exact bytes that will be uploaded as `latest.json` (the record). Uploads nothing. |
| Publish | `release-desktop --publish` (a beta: `--beta` too) | Publishes **exactly what the prepare run left in `dist/`**: no build, no `--notes` (it refuses `--notes`). A draft, every asset read back, then published, then the public addresses read back. |

The prepare run refuses, before the long build, while this repository has changes that are not committed, while its commit is
not on the public `main` (push first, on the user's word), without
`TAURI_SIGNING_PRIVATE_KEY` or `desktop/src-tauri/tauri.updater.conf.json`, when the releases repository is missing, not
public or empty (no commit to put a tag on), and when a release `v<ver>` already exists there, draft or published. After the
build (`desktop-build`) it refuses a `.sig` that does not carry `version:<ver>` in its signed comment, a program that names
what `desktop/organization/` holds, and a checkout that moved meanwhile.

The publish run refuses, with the reason, unless `dist/` holds exactly one installer of `<ver>` (the version in
`desktop/Cargo.toml`), its `.sig` carrying `version:<ver>` (exactly one `version:` field), the source link, and the record of
this channel, which must be the feed a prepare run writes for these facts: exactly the keys `version`, `notes` (a string),
`pub_date` (an RFC 3339 date-time) and `platforms`; one platform; `url` and `signature` derived from the installer name and the
`.sig`. A stable publish refuses while only a beta record exists for the version, and a beta publish while only a stable one
does. Then it:

1. creates release `v<ver>` (title `AI Bridge <ver>`, a beta `AI Bridge <ver> (beta)`, the notes as its body) as a **draft**, invisible to the public, with the
   assets, its tag to go on an empty commit of its own that it first adds to the releases repository's default branch
   (GitHub dates and lists a release by the commit its tag points at, so the releases page stays in order);
2. downloads every asset back and compares it byte for byte with `dist/`;
3. only then publishes it: a stable release marked Latest, which moves the stable feed in one step; a beta as a prerelease that
   is not Latest, after which it replaces the `latest.json` of the `beta` release (a delete and then an upload, so for a
   moment the beta feed is missing and beta users get the stable answer, which costs them nothing);
4. reads the public feed address and the installer address back as installed apps do (with `curl`, a few tries a few seconds
   apart) and fails if they are not byte for byte the record and the built installer.

Rerunning `--publish` after a failure continues where it stopped: an existing release `v<ver>` that holds exactly these files
and has the right prerelease flag is reused, and a draft is then published. A release that is already published is never
edited again, so it is never made Latest over a newer one. A release `v<ver>` that holds anything else is refused, never
replaced. A draft this run created and could not verify is deleted by the run itself.

## One-time set-up (the user's, not yours)

The signing key and the releases repository are the user's. The key never enters this repository, and you never read, print,
copy or store it. If something below is missing, give the user these steps and wait:

1. Make the key pair, with the private key **outside the repository**:
   `pnpm -C desktop tauri signer generate -w <a path outside the repository>` (choose a password).
2. Copy `desktop/src-tauri/tauri.updater.conf.json.example` to `desktop/src-tauri/tauri.updater.conf.json` and paste the
   contents of the `.pub` file the command wrote into `pubkey`. Leave `endpoints` as the example has it: the stable feed URL.
3. Commit `tauri.updater.conf.json` (a public key is public). Without that file the app builds with updates switched off,
   and `release-desktop` refuses.
4. Create the releases repository once: `gh repo create Birkankader/ai-bridge-releases --public --add-readme`. It must be
   public, because an app cannot carry a token and every asset must download without one, and it needs at least one commit,
   because a release needs a tag on a commit (`--add-readme` makes it).
5. Log `gh` in as the owner, with the `repo` scope (`gh auth status` shows both). The runs also need `curl`, Node.js (JSON
   checks) and Python 3 (it writes the feed).

For each release session the user sets `TAURI_SIGNING_PRIVATE_KEY` (the key text, or the path of its file; there is no `..._PATH` variant)
and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the shell the release runs from. Check only that the first is set
(`[ -n "$TAURI_SIGNING_PRIVATE_KEY" ]`); do not print either.

## Preconditions

1. [/precheck](../precheck/SKILL.md) was run on this tree and every check is PASS. If it was not, run it first. Any FAIL
   blocks the release.
2. **The releases repository is ready, read-only.** `gh auth status` shows the owner logged in with the `repo` scope, and
   `gh repo view Birkankader/ai-bridge-releases --json visibility,isEmpty` shows `PUBLIC` and `false`. If it is missing,
   private or empty, give the user step 4 of the set-up and stop; do not create or change it yourself.
3. The version is bumped consistently (`[workspace.package] version` in `desktop/Cargo.toml`, copied by `desktop-version`
   into the two `package.json` files) and is greater than the version in the published stable feed
   (`curl -fsSL --max-time 10 https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`; a 404
   before the first stable release is expected). `gh release view v<ver> --repo Birkankader/ai-bridge-releases` must find no
   release: the prepare run refuses a `v<ver>` that exists, draft or published.
4. This repository is **clean and pushed** (`git status --porcelain` prints nothing, and `HEAD` is on `origin/main`).
   `release-desktop` refuses otherwise, because the release links to that commit as its source. Push only when the user says so.
5. A release notes file exists, outside this repository: `--notes <file>`. Its text becomes `notes` in the feed and the body
   of the GitHub release; it must be non-empty and describe what a user sees.
6. `desktop/src-tauri/tauri.updater.conf.json` exists with a real public key, and the signing variables above are set.
7. The channel is clear: stable, or a beta (`--beta` on **both** runs). If the user did not say, ask.

## Step 1 — Prepare (changes nothing in production)

```bash
bash ./scripts/build.sh release-desktop --notes <notes-file>            # a beta: add --beta
```

This first makes its own checks (a clean, public commit, the key, the updater configuration, the releases repository, an existing
`v<ver>`), then builds the signed installer (`desktop-build`, for no organization), which
takes a while (Rust 1.88 and Python 3, see [build](../build/SKILL.md)), checks that the `.sig` signs `version:<ver>`, and
writes the record (`dist/release-<ver>.feed.json`, a beta `dist/release-<ver>.beta.feed.json`). It uploads nothing.

Then show the result and stop:

```bash
ls -l dist/ai-bridge-desktop-<ver>-* dist/release-<ver>.*feed.json
sha256sum dist/ai-bridge-desktop-<ver>-*
```

Report the version and the channel, the three file names with their SHA-256, and the `notes`, `pub_date` and `url` the feed
will show (read the record; the signature is a long base64 line, say only that it is present). The `url` must be
`https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/<setup>`. Ask: "Publish?"

Between the two runs, change nothing: not `dist/` (do not run `clear-cache` or `desktop-build`, and do not edit
the record), and not the version. The publish run checks `dist/` against the feed a prepare run writes for those files, and a
mismatch refuses it. If the user wants the release changed (other notes, another build), prepare again: nothing has been
uploaded yet.

## Step 2 — Publish (only after an explicit "publish" in chat)

Only when the user has said, in this conversation, to publish **this version** on **this channel**:

```bash
bash ./scripts/build.sh release-desktop --publish                       # a beta: add --beta
```

No `--notes` and no build: the notes are already in the record, and the script refuses `--notes` here. It checks `dist/` as
described above, creates the draft, reads every asset back, publishes, and reads the public feed and installer back. If it
refuses, report the reason and let the user fix it; do not work around the checks (no editing the record, no copying files
into `dist/` to make a check pass, no `gh release` command of your own that creates, edits, uploads, publishes or deletes).

### When something goes wrong

- **A check of `dist/` refused** (another version, a second installer, a record that is not the feed the prepare run would
  write, a stable publish of a version prepared as a beta or the other way round): nothing was uploaded. Report the reason;
  usually the way out is to prepare again.
- **The run failed after it created the release** (the network dropped, GitHub refused an upload, an asset read back
  differently, the public addresses did not answer with the record and the installer): report what it printed. A draft the
  run created and could not verify is already deleted by the run itself. Otherwise, once the user says so, run the same
  `--publish` again: it continues where it stopped, reuses a release `v<ver>` that holds exactly these files with the right
  prerelease flag, publishes a draft, and never edits a release that is already published.
- **A leftover draft `v<ver>` that holds other files** (a run that was killed during an upload, say): the run refuses it and
  never replaces it. Look at it read-only (`gh release view v<ver> --repo Birkankader/ai-bridge-releases`) and tell the user.
  Deleting it is theirs, and only ever for a draft: `gh release delete v<ver> --repo Birkankader/ai-bridge-releases --yes`.
  Then the publish can run again.
- **A published release `v<ver>` that holds other files** is refused too, and nothing deletes it: a published release is never
  deleted and a tag is never reused. Report it and stop; the next release is a new version.
- **Withdrawing a bad stable release** (by hand, the user's decision): mark the previous release Latest,
  `gh release edit v<previous> --latest --repo Birkankader/ai-bridge-releases`. New checks then stop offering the bad one;
  installed apps never downgrade, so a copy that already installed it keeps it until a newer version comes. The fix is a new
  version.

Every command in this list that changes the releases repository (a rerun of `--publish`, `gh release delete`,
`gh release edit`) is the user's call: run one only after an explicit go-ahead in this conversation.

## Step 3 — Hand over

Tell the user the release is published and that the run read the public feed back. Continue with
[/release-monitor](../release-monitor/SKILL.md) to confirm it from the outside, the beta feed included for a beta.

## Never

- Push or tag **this** repository unless the user asks, and then ask where (which remote, which branch). Pushing and tagging
  stay with the user.
- Read, print, log, copy or store `TAURI_SIGNING_PRIVATE_KEY`, its password, or the key file, or put them (or a path to them
  that is not the user's) in any file in any repository.
- Create the releases repository, or create, edit, upload to, publish or delete a release there yourself; the script makes
  releases, and the ways out above are the user's. Reading (`gh release list`, `gh release view`) is fine.
- Delete a published release, or reuse a version number or a tag with different files. A different installer under a known
  version would break the signatures installed apps verify.
- Change anything in `dist/` or the version between the two runs, or pass `--notes` to `--publish`.
- Publish without the preceding explicit go-ahead, or on an earlier "yes" for another version or channel.
- Change the feed URLs, the repository name, the `beta` release, the identifier or the `latest.json` layout.
