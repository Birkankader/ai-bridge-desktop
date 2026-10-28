---
name: release-monitor
description: Watch a published AI Bridge Desktop release go live: poll the update feed https://birkankader.com/apps/ai-bridge/latest.json until it shows the new version, check that the versioned setup, its .sig and the source zip are served and match the local build, and tell the user what to check on the website's build or in the app when they do not. Read-only. Trigger on: release monitoring, release-monitor, is the release live, update feed, check the feed, sürüm takibi, yayın kontrolü.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# release-monitor — Is the Release Live?

There is no store review to wait for: a release is live when the website build that [/deploy](../deploy/SKILL.md) triggered has
finished and serves the new files. This skill checks exactly that and changes nothing. If the user asks about "approval" or a
"marketplace", say that AI Bridge has none and monitor the update feed instead.

Base URL: `https://birkankader.com/apps/ai-bridge`

## What to check

Read the local version once: the `version` in `[workspace.package]` of `desktop/Cargo.toml` (call it `<ver>`;
`grep -m1 '^version' desktop/Cargo.toml`). The setup is `ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`, with `<arch>` `x64`
(feed platform `windows-x86_64`) or `arm64` (`windows-aarch64`).

1. **`latest.json`** — `curl -fsS --max-time 10 <base>/latest.json`: `version` equals `<ver>`; `notes` is the text of the
   notes file; `pub_date` is recent; the platform entry has a non-empty one-line `signature` and a `url` that is exactly
   `<base>/<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`. Note `url` and `signature`.
2. **The setup is served** — `curl -fsSI --max-time 10 <url>` answers `200` with a plausible `Content-Length` (megabytes, not a
   few hundred bytes of an error page).
3. **The signature file** — `curl -fsS --max-time 10 <url>.sig`: its content, with whitespace removed, equals the feed's
   `signature`.
4. **The source zip** — `curl -fsSI --max-time 10 <base>/<ver>/ai-bridge-desktop-<ver>-source.zip` answers `200`.
5. **Checksums (optional but preferred)** — if the local `dist/` still holds the build that was published, download the setup
   (and the zip) into a temporary directory (the scratchpad or `mktemp -d`, never into the repository), run `sha256sum`, compare
   with `dist/<same file>`, then delete the downloads. The feed carries a signature, not a hash, so equality with the local file
   is the check that the served bytes are the built ones.

This skill does not verify the signature itself: the app does that against the public key it was built with, before it installs
anything.

## Polling

Poll about every 60 seconds, for up to about 15 minutes, until check 1 shows `<ver>`. Keep each poll short and print one line
per attempt (`attempt 4: latest.json 0.13.0, waiting for 0.14.0`). Stop early as soon as everything passes. A feed that still
shows the old version is normal while the website builds, and it is harmless: installed apps keep working on the old version.

If it times out:

- Say that the version is not live yet and which check failed (old `latest.json`, 404 on the setup, the `.sig` that does not
  match the feed, checksum mismatch).
- Ask the user to check the **deploy log of the website's build** (this session has no access to it) and the latest commit of the
  website's `main` branch, which should be "AI Bridge desktop `<ver>`".
- A checksum or signature mismatch is serious: do not call the release good, and tell the user not to announce it. Installed
  apps refuse an update whose signature does not verify, so the damage is a stuck update, not a broken app, but the user must fix
  the published files.

## When it is live

Report a table:

```
| Check                              | Result |
|------------------------------------|--------|
| latest.json version = 0.14.0       | PASS   |
| setup URL (200, expected name)     | PASS   |
| .sig equals the feed's signature   | PASS   |
| source zip (200)                   | PASS   |
| SHA-256 of setup and zip vs dist/  | PASS   |
```

The last step is the user's: in an installed older copy, **Settings → About → Updates → Check now** should offer `<ver>` (or
the banner "AI Bridge `<ver>` is available" appears about 15 seconds after the app starts, with "Check for updates on start"
on). Remind them of that; this skill cannot see the app.

## Never

Modify, push, delete or re-upload anything, and never write into the repository or the website checkout. This skill only reads.
