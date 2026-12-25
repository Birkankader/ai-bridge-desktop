---
name: release-monitor
description: Watch a published AI Bridge Desktop release go live: poll the update feed https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json (and the beta feed for a beta) until it shows the new version, check that the setup, its .sig and the source link of release v<ver> are served and match the local build, and tell the user what to check on GitHub or in the app when they do not. Read-only. Trigger on: release monitoring, release-monitor, is the release live, update feed, check the feed, sürüm takibi, yayın kontrolü.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# release-monitor — Is the Release Live?

There is no store review to wait for: [/deploy](../deploy/SKILL.md)'s publish run makes the release public in one step and
reads the feed back itself. This skill checks from the outside, as an installed app would, and changes nothing. If the user
asks about "approval" or a "marketplace", say that AI Bridge has none and monitor the update feed instead.

Releases: `https://github.com/Birkankader/ai-bridge-releases/releases` (call the repository `<repo>`,
`Birkankader/ai-bridge-releases`)

- Stable feed: `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`, the `latest.json` of
  the release GitHub marks Latest.
- Beta feed: `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json`, the `latest.json` of the
  prerelease tagged `beta`. A beta release `v<ver>` is never Latest and has no `latest.json` of its own.
- Assets of a version: `https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/<file>`.

GitHub answers these addresses with a redirect to its download host, so every `curl` below follows redirects (`-L`).

## What to check

Read the local version once: the `version` in `[workspace.package]` of `desktop/Cargo.toml` (call it `<ver>`;
`grep -m1 '^version' desktop/Cargo.toml`). The setup is `ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`, with `<arch>` `x64`
(feed platform `windows-x86_64`) or `arm64` (`windows-aarch64`). Ask whether it was a stable release or a beta if the user did
not say; for a beta, `<feed>` below is the beta feed, otherwise the stable feed.

1. **The feed** — `curl -fsSL --max-time 10 <feed>`: `version` equals `<ver>`; `notes` is the text of the notes file;
   `pub_date` is recent; the platform entry has a non-empty one-line `signature` and a `url` that is exactly
   `https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`.
   Note `url` and `signature`. For a beta, also check that the stable feed did **not** move to `<ver>`.
2. **The setup is served** — `curl -fsSIL --max-time 30 <url>` ends in `200` with a plausible `Content-Length` (megabytes,
   not a few hundred bytes of an error page).
3. **The signature file** — `curl -fsSL --max-time 10 <url>.sig`: its content, with whitespace removed, equals the feed's
   `signature`.
4. **The source link** — `curl -fsSL --max-time 30 https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/ai-bridge-desktop-<ver>-source.txt`
   names a commit of `https://github.com/Birkankader/ai-bridge-desktop`, and `curl -fsSIL` of that address ends in `200`.
   (Releases up to 0.101.0 have `ai-bridge-desktop-<ver>-source.zip` instead.)
5. **The release itself (read-only)** — `gh release view v<ver> --repo <repo>`: not a draft; for a stable release not a
   prerelease, for a beta a prerelease; the assets are exactly the setup, its `.sig`, the source link and, for a stable
   release, `latest.json`. `gh release list --repo <repo> --limit 5` shows which release is Latest (it should be `v<ver>` for
   a stable release, and not for a beta). If `gh` is missing or not logged in, mark this check `SKIPPED` with the reason.
6. **Checksums (optional but preferred)** — if the local `dist/` still holds the build that was published, download the setup
   with `curl -fsSL -o` into a temporary directory (the scratchpad or `mktemp -d`, never into the repository), run `sha256sum`, compare
   with `dist/<same file>`, then delete the downloads. The feed carries a signature, not a hash, so equality with the local file
   is the check that the served bytes are the built ones.

This skill does not verify the signature itself: the app does that against the public key it was built with, before it installs
anything.

## Polling

Poll about every 60 seconds, for up to about 15 minutes, until check 1 shows `<ver>`. Keep each poll short and print one line
per attempt (`attempt 4: latest.json 0.13.0, waiting for 0.14.0`). Stop early as soon as everything passes. There is no site
build to wait for, so a feed that still shows the old version after the publish run said it read the feed back is worth a
closer look, but it is harmless: installed apps keep working on the old version. A beta feed that answers 404 for a moment
right after a beta publish is expected (its `latest.json` is deleted, then uploaded); keep polling.

If it times out:

- Say that the version is not live yet and which check failed (old feed, 404 on the setup, the `.sig` that does not match the
  feed, checksum mismatch, a release that is still a draft or not Latest).
- Show what `gh release view v<ver> --repo <repo>` and `gh release list --repo <repo> --limit 5` say (read-only), and ask the
  user to look at the end of the `release-desktop --publish` output. A release that is still a draft means the publish run
  stopped before publishing; rerunning it is [/deploy](../deploy/SKILL.md)'s, on the user's go-ahead.
- A checksum or signature mismatch is serious: do not call the release good, and tell the user not to announce it. Installed
  apps refuse an update whose signature does not verify, so the damage is a stuck update, not a broken app. A published
  release is never edited or deleted; the way out is the one [/deploy](../deploy/SKILL.md) describes (mark the previous
  release Latest, then a new version), and it is the user's.

## When it is live

Report a table:

```
| Check                              | Result |
|------------------------------------|--------|
| latest.json version = 0.14.0       | PASS   |
| setup URL (200, expected name)     | PASS   |
| .sig equals the feed's signature   | PASS   |
| source link (200)                  | PASS   |
| release v0.14.0 (published, Latest)| PASS   |
| SHA-256 of the setup vs dist/      | PASS   |
```

The last step is the user's: in an installed older copy, **Settings → Updates & about → Check for updates** (up to 0.101.0
**Settings → About & diagnostics → Check now**) should offer `<ver>` (or the banner "AI Bridge `<ver>` is available"
appears about 15 seconds after the app starts, with "Check for updates on start" on). Remind them of that; this skill
cannot see the app.

## Never

Modify, push, delete or re-upload anything, and never write into this repository or the releases repository: no
`gh release create`, `edit`, `upload`, `delete` or `delete-asset`, and no `gh repo` command that changes something.
`gh release view`, `gh release list` and `curl` are the tools. This skill only reads.
