---
name: precheck
description: Pre-release review for AI Bridge Desktop before a release is prepared or published: version consistency against the live update feed, the updater configuration and public contracts, release notes, all test layers, the installer build (with its helper program), the shape of latest.json, the source archive and untracked files, secrets, and CI. Reports a PASS/FAIL table and blocks /deploy on any FAIL. Trigger on: precheck, pre-deploy check, pre-release review, release readiness, is it ready to release, ön kontrol, yayın öncesi kontrol.
---

> This document is written in English; if the user communicates in another language, read it and relay it translated into the user's language.

# precheck — Review Before a Release

Runs the checks a release must pass, in order, and ends with a PASS/FAIL table. **Any FAIL means: do not run `/deploy`.**
It applies to AI Bridge's own update feed on GitHub Releases
(`https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`) and to what `release-desktop` will
write into `dist/` (the prepare run) and then publish as release `v<ver>` of `Birkankader/ai-bridge-releases` (the
`--publish` run, which publishes exactly what the prepare run left and builds nothing). [pr-checklist](../pr-checklist/SKILL.md) covers the PR-level checks (rebase, feature docs,
principles); this skill covers release-level checks.

Run every build command through `bash ./scripts/build.sh` (see [build](../build/SKILL.md): Rust 1.88, one `desktop-*`
command at a time, Git Bash on Windows). Do not change anything while checking; report, and let the user decide. Never
read, print or store the signing key (`TAURI_SIGNING_PRIVATE_KEY`) or its password: check only whether the variable is set.

## Checks

### 1. Versions

```bash
bash ./scripts/build.sh desktop-version --check
grep -m1 '^version' desktop/Cargo.toml          # in [workspace.package]
grep -m1 '"version"' desktop/package.json webview/package.json
grep -c '"version"' desktop/src-tauri/tauri.conf.json
curl -fsSL --max-time 10 https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json
gh release list --repo Birkankader/ai-bridge-releases --limit 10      # read-only
gh release view v<ver> --repo Birkankader/ai-bridge-releases          # read-only; should find no release
```

- `desktop-version --check` passes: the three local versions are equal, every crate uses `version.workspace = true`, and
  `tauri.conf.json` has no `version` (the `grep -c` prints 0).
- The version is `x.y.z`, and **greater** than `version` in the published `latest.json` (and, for a beta, greater than the
  version of the beta feed, `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json`).
  Installed apps only update to a higher version.
- `Birkankader/ai-bridge-releases` has no release `v<ver>`, draft or published (`gh release view` answers "release not
  found"): the prepare run refuses one, and a tag is never reused. A leftover draft is the user's to delete (see
  [/deploy](../deploy/SKILL.md)); a published one means the version is spent and needs a bump.
- If `curl` fails (offline), or the feed does not exist yet (the first release: a 404), mark the comparison `SKIPPED` with the
  reason, not PASS, and say what is unverified. If `gh` is missing or not logged in, mark the release check `SKIPPED` too.

### 2. Updater configuration and public contracts

- `desktop/src-tauri/tauri.updater.conf.json` exists and is **tracked** (`git ls-files desktop/src-tauri/tauri.updater.conf.json`
  prints it). Its `pubkey` is a real public key (one line of base64, not the example's sentence), its `endpoints` is
  exactly `["https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json"]` (the app derives the
  beta feed from it), and it sets `"requireSignedVersion": true` **under `plugins.updater`** (the feed is
  unsigned; this makes the updater compare the announced version with the one inside the signature). `release-desktop` and
  `desktop-build` parse the JSON for exactly that key, so the same text in another section or in a string does not count.
  `release-desktop` runs the key check, but it runs it after other work: do it here.
- `identifier` in `desktop/src-tauri/tauri.conf.json` is still `com.birkankader.ai-bridge.desktop`. **The feed URLs, the
  repository `Birkankader/ai-bridge-releases`, its `beta` release and the identifier are public contracts**: installed apps
  poll those URLs and the updater matches that identifier. Any change to them is a FAIL, whatever the reason.
- The releases repository is ready (read-only): `gh auth status` shows the owner logged in with the `repo` scope, and
  `gh repo view Birkankader/ai-bridge-releases --json visibility,isEmpty` shows `PUBLIC` and `false`. The prepare run refuses
  a repository that is missing, not public or empty; creating it is the user's one-time step (see
  [/deploy](../deploy/SKILL.md)). Without `gh`, mark `SKIPPED` with the reason.
- `TAURI_SIGNING_PRIVATE_KEY` is set in the shell that will run the release (check with `[ -n "$TAURI_SIGNING_PRIVATE_KEY" ]`;
  never print it). If it is not set, mark `SKIPPED` and tell the user to set it (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) before
  `/deploy`. The variable holds the key text (or the path of its file); there is no `..._PATH` variant.

### 3. Release notes

The prepare run of `release-desktop` needs `--notes <file>`, and its text becomes `notes` in `latest.json` and the body of the
GitHub release (the `--publish` run takes no notes: they are already in the record in `dist/`). Ask the user for the file, or help
write one. It must be non-empty, have no placeholder text ("TODO", "Add notes here"), and describe what a user sees, not the
implementation. Keep the file **outside this repository**: an untracked file here makes `release-desktop` refuse.

### 4. Tree

```bash
git status --porcelain
git ls-files --others --exclude-standard
git branch --show-current
git log --oneline origin/main..HEAD
```

- The tree is clean, untracked files included (the first two commands print nothing), and pushed (the last prints nothing):
  the prepare run refuses otherwise, because a release links to its commit on the public `main` as its source. Files under
  `ignore/` are ignored by git and do not count.
- The branch is the one the user means to release from.

### 5. Gates

```bash
bash ./scripts/build.sh wv-lint
bash ./scripts/build.sh wv-test
bash ./scripts/build.sh desktop-lint
bash ./scripts/build.sh desktop-test
bash ./scripts/build.sh script-test
```

All pass. Report counts per command. A test that fails only on this machine still counts as FAIL until the user decides.

### 6. Installer and helper program

```bash
bash ./scripts/build.sh desktop-build
ls -l dist/ai-bridge-desktop-<ver>-windows-*-setup.exe dist/ai-bridge-desktop-<ver>-windows-*-setup.exe.sig
```

- `desktop-build` succeeds and `dist/` holds the setup, named `ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`, with `<ver>`
  equal to the local version. With the key set and `tauri.updater.conf.json` present the build also writes the `.sig`
  (non-empty, one line of text); without it the build is unsigned, which is a FAIL for a release.
- **The installer contains the helper program.** The chat starts `ai-bridge-agent-tools` from the app's own folder, and the
  installer ships it as a Tauri sidecar. Evidence, strongest first: (a) `7z l <setup>` lists `ai-bridge-agent-tools.exe` (an
  NSIS setup opens in 7-Zip; skip this if 7-Zip is not installed); (b) `desktop/src-tauri/tauri.bundle.conf.json` lists
  `externalBin` `binaries/ai-bridge-agent-tools` and `desktop/src-tauri/binaries/ai-bridge-agent-tools-<target-triple>.exe`
  was written by this build. With only (b), say so in the table; do not claim (a).
- **The `.sig` signs the version.** Its text is the base64 of a minisign signature file, whose signed (trusted) comment holds
  `version:<ver>` as one of its tab separated fields. With `requireSignedVersion` on, an installed app refuses an update
  whose signed version is missing or differs from the announced one. `release-desktop` checks it in both runs (prepare and
  `--publish`) and refuses otherwise; here it is enough to see that the prepare run did not refuse.
- The installer is per user (`installMode: currentUser` in `tauri.conf.json`) and has no custom NSIS script; a test in the app
  crate pins both and the identifier, so a green `desktop-test` covers them. It shows the AGPL text on its install page
  (`bundle.licenseFile`).

An install-and-update run on a throwaway Windows profile (installs, runs, updates from a local test feed, uninstalls without
touching `~/.ai-bridge`) is the user's final validation. Never run an installer on the user's own profile from here.

### 7. Update feed shape

`latest.json` is Tauri's static feed. For the live file now, and again for the record after `/deploy` prepared the
release (`dist/release-<ver>.feed.json`, or `dist/release-<ver>.beta.feed.json` for a beta: the exact bytes the publish run
uploads as `latest.json`), check:

- exactly the keys `version`, `notes`, `pub_date`, `platforms`;
- `version` is `x.y.z`; `notes` is non-empty; `pub_date` is `YYYY-MM-DDThh:mm:ssZ`;
- `platforms` has `windows-x86_64` (x64) and/or `windows-aarch64` (arm64), each with only `signature` and `url`; the record
  has exactly one platform, the one of the installer in `dist/`;
- `signature` is the non-empty content of the `.sig` file as one line (no spaces or newlines);
- `url` is `https://github.com/Birkankader/ai-bridge-releases/releases/download/v<ver>/ai-bridge-desktop-<ver>-windows-<arch>-setup.exe`.

The `--publish` run refuses a record that is not the feed a prepare run writes for the files in `dist/` (an edit after the
review, another platform, a url or signature that does not follow from the installer and its `.sig`), and a stable publish
refuses a version that has only a beta record, and the other way round.

If there is no live feed yet, say so; the record is then the only one checked.

### 8. Source archive and legal

- `bash ./scripts/build.sh source-zip` builds `dist/ai-bridge-desktop-<ver>-source.zip` (needs Python 3). No release
  carries it (a release links to its commit), but it proves that a checkout builds itself. It then runs `source-zip-check` on the zip, which holds the zip to exactly the list
  `source-zip` packed from (the same `git ls-files` call: a missing entry fails, and so does a file entry that is not in the
  list; directory entries do not count), checks that the scripts `build.sh` sources
  or runs are in it, and runs `bash ./scripts/build.sh -h` in an unpacked copy; **a zip that fails is deleted**, so a zip that
  is there passed. List it (`unzip -l`, or `python -c "import zipfile…"`) and confirm it holds `LICENSE`,
  `COMMUNITY_NOTICE.md` and `desktop/Cargo.toml`, and holds **no** `ignore/`, `.env` files (only `.env.example`),
  `node_modules/`, `desktop/target/`, `desktop/src-tauri/binaries/` or `dist/` entries.
- `LICENSE` and `COMMUNITY_NOTICE.md` are present, and the README links to both.
- The app sends no telemetry. Its only own network request is the update check against GitHub (`github.com`, the feed of
  `Birkankader/ai-bridge-releases`; CLAUDE.md, the Privacy panel in Settings → Updates & about says so); a new outbound request needs a
  matching line in that panel.

### 9. Secrets

```bash
git ls-files | grep -E '(^|/)\.env'
git ls-files | grep -iE '\.(key|pem|p12|pfx)$'
```

- Only `.env.example` is tracked; no key, certificate or minisign key file is. The first command prints only `.env.example`;
  the second prints nothing.
- **No secret key anywhere in the tree.** The first line of a secret key file made by `tauri signer generate` (rsign) or by
  minisign is `untrusted comment: <tool> encrypted secret key`, and the text of such a key (what `TAURI_SIGNING_PRIVATE_KEY`
  holds) is the base64 of the whole file, so it starts with the base64 of that line. The scan looks for both, for both tools, in
  every file that is tracked or untracked and not ignored, in two passes: `git grep` finds the plain and the base64 form, and a
  small `node` scan of the same file list finds the same markers encoded as UTF-16LE (what Windows PowerShell's `>` writes when
  it saves a key; `git grep` does not see it). It looks for the *secret* key marker, not for the base64 prefix
  every minisign file starts with: the public key in `tauri.updater.conf.json` and the test public keys carry that prefix and
  are meant to be there. The patterns are built when the scan runs, so that this file does not contain them and does not match
  itself. A control finds a made-up key in each of the three forms first (otherwise a typo would make the scan pass), then the
  tree is scanned. **Any hit is a FAIL**, and the matching files are listed (names only; never print the match).
  **So is a scan that could not finish**: only exit status 1 of `git grep` means "no hit" (0 is a hit, and 2 or more is an
  error, such as a repository it cannot read), and the same holds for the file list. The `node` scan gives its verdict as a
  line it prints, `KEYSCAN none` or `KEYSCAN hit`, and exits 0; the wrapper reads that line and the status and nothing else,
  and anything else is an error. So no exit status of node's own can read as "no hit": not 1 (an uncaught exception, a syntax
  error), not 10 (node's "Internal JavaScript Run-Time Failure"), not 127 (no node), and neither can a node that prints
  nothing. The names of the files that hold a marker go to stderr, never the match. An error is never a PASS.

  ```bash
  patterns="$(mktemp)"; list="$(mktemp)"; control_dir="$(mktemp -d)"; controls=0
  for tool in rsign minisign; do
    marker="$(printf '%s encrypted secret key' "$tool")"
    printf '%s\n' "$marker" "$(printf 'untrusted comment: %s' "$marker" | base64 | tr -d '\n')"
  done > "$patterns"
  # scan_utf16 <file with NUL separated names>: prints the names of the files that hold a pattern encoded as
  # UTF-16LE (to stderr). Exit 0: some do. 1: none. 2 or more: no verdict (it could not read the input or a file,
  # or node crashed; a file that is deleted from the work tree, or a directory, is skipped). The verdict is a line
  # the node program prints, KEYSCAN none or KEYSCAN hit, with exit status 0; it is read from that line alone, and
  # anything else (another line, no line, any other status) is no verdict. Node exits 1 for an uncaught exception
  # or a syntax error, 10 for an internal JavaScript failure and 127 when it is not there: none of that can read
  # as "no hit". A status of 2 or more is passed on as it is, any other is mapped to 2.
  scan_utf16() {
    local out status=0 printed
    out="$(node -e '
  process.on("uncaughtException", (error) => {
    console.error("the UTF-16LE scan crashed: " + (error && error.message));
    process.exit(2);
  });
  const fs = require("fs");
  const [patternFile, listFile] = process.argv.slice(1);
  const needles = fs.readFileSync(patternFile, "utf8").split("\n").filter(Boolean).map((line) => Buffer.from(line, "utf16le"));
  let hit = false;
  let failed = false;
  for (const name of fs.readFileSync(listFile).toString("utf8").split("\0").filter(Boolean)) {
    let data;
    try {
      data = fs.readFileSync(name);
    } catch (error) {
      if (error.code === "ENOENT" || error.code === "EISDIR") continue;
      console.error(name + ": " + error.code);
      failed = true;
      continue;
    }
    if (needles.some((needle) => data.includes(needle))) {
      console.error(name);
      hit = true;
    }
  }
  if (failed) process.exitCode = 2;
  else process.stdout.write(hit ? "KEYSCAN hit\n" : "KEYSCAN none\n");
  ' -- "$patterns" "$1")" || status=$?
    out="${out%$'\r'}"
    if [ "$status" -eq 0 ] && [ "$out" = "KEYSCAN hit" ]; then return 0; fi
    if [ "$status" -eq 0 ] && [ "$out" = "KEYSCAN none" ]; then return 1; fi
    if [ -z "$out" ]; then printed="nothing"; else printed="something other than a verdict line"; fi
    echo "the UTF-16LE scan gave no verdict (node exited with status $status and printed $printed)" >&2
    if [ "$status" -ge 2 ]; then return "$status"; fi
    return 2
  }
  printf 'untrusted comment: %s encrypted secret key\n' rsign | grep -q -F -f "$patterns" && echo "control, raw: found" && controls=$((controls + 1))
  printf 'untrusted comment: %s encrypted secret key' minisign | base64 | tr -d '\n' | grep -q -F -f "$patterns" && echo "control, base64: found" && controls=$((controls + 1))
  (cd "$control_dir" \
    && node -e 'process.stdout.write(Buffer.from(process.argv[1], "utf16le"))' -- "$(printf 'untrusted comment: %s encrypted secret key' rsign)" > key.txt \
    && printf 'key.txt\0' > names && scan_utf16 names > /dev/null 2>&1) && echo "control, UTF-16LE: found" && controls=$((controls + 1))
  git ls-files -z --cached --others --exclude-standard > "$list"; list_status=$?
  git grep --untracked -a -l -F -f "$patterns" -- .; grep_status=$?
  scan_utf16 "$list"; utf16_status=$?
  if [ "$controls" -ne 3 ]; then
    echo "FAIL: a control did not find its marker, so the scan proves nothing"
  elif [ "$list_status" -ne 0 ] || [ "$grep_status" -ge 2 ] || [ "$utf16_status" -ge 2 ]; then
    echo "FAIL: the scan could not finish (git ls-files $list_status, git grep $grep_status, node $utf16_status), so it proves nothing"
  elif [ "$grep_status" -eq 0 ] || [ "$utf16_status" -eq 0 ]; then
    echo "FAIL: the files above hold a secret key marker"
  else
    echo "PASS: no secret key marker in $(git ls-files --cached --others --exclude-standard | wc -l | tr -d ' ') tracked and untracked files"
  fi
  rm -rf "$patterns" "$list" "$control_dir"
  ```

  Run on this tree (2026-10-28, after the scan was last changed: R7f, the verdict line of the node pass), it printed exactly:

  ```
  control, raw: found
  control, base64: found
  control, UTF-16LE: found
  PASS: no secret key marker in 3145 tracked and untracked files
  ```

  All three controls must print `found` and the last line must start with `PASS`; the file count changes with the tree.
  `scripts/test/key-scan.test.sh` runs this very snippet (it takes it out of this file) against planted keys in temporary
  repositories: each form, tracked and untracked, a `git grep` that fails, a `node` that fails or crashes, a `node` that exits 10 or prints no verdict line (both are errors, not a "no hit"), and a repository `git` cannot read.
- `VITE_*` and `AI_BRIDGE_PUBLIC_*` values are exposed to the WebView: no secrets there. The signing key never enters a `.env`
  file either; it is set in the shell. Name keys only, never print values.

### 10. CI

```bash
git rev-parse HEAD
gh run list --workflow ci.yml --branch <branch> --limit 5
```

The run for the commit to release succeeded on both `ubuntu-latest` and `windows-latest`. On Windows `gh` may be missing
from Git Bash's `PATH` (use `gh.exe` from PowerShell). If `gh` is not available or not logged in, mark `SKIPPED` with the reason
and ask the user to confirm the run by hand.

## Output

```
| # | Check                          | Result | Evidence |
|---|--------------------------------|--------|----------|
| 1 | Versions (local 0.14.0 > 0.13.0) | PASS   | desktop-version --check, latest.json |
| 2 | Updater configuration          | PASS   | tauri.updater.conf.json tracked, endpoint and identifier unchanged |
| … | …                              | …      | … |
```

Results are `PASS`, `FAIL` or `SKIPPED` (with the reason). End with one line: **READY** (all PASS, no unexplained SKIPPED)
or **NOT READY: do not deploy** with the list of FAILs. Offer `/deploy` only on READY.
