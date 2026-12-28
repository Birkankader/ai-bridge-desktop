# AI Bridge

Developer and publisher of this independent distribution: **Birkan Kader**.
Copyright (c) 2026 Birkan Kader for the AI Bridge modifications.
Pre-existing source authors retain their original copyrights.

This is a modified local distribution, prepared on 2026-09-08 from
[Swttch v0.30.1](https://github.com/Swttch/swttch/tree/v0.30.1), commit
`8c4264187610b6a1aace281d88e34d09ac28c4d7`. It is not an official Swttch release.
Original authorship, copyright notices and the GNU Affero General Public License
version 3 are retained; see `LICENSE` and the upstream source headers.

The display name of the application is AI Bridge.

The React interface (`webview/`) started from Swttch's and keeps its notices. The Rust
core (`desktop/crates`) and the Tauri desktop app (`desktop/src-tauri`) were written for
AI Bridge after the move to a desktop app: parts of the core port the behaviour of
Swttch's Node.js backend (`docs/desktop/PARITY.md`), and the built-in agent runtime and
its tools are new.

AI Bridge modifications and release preparation: 2026-09-08, Birkan Kader.
This software is distributed under GNU AGPL v3 without warranty.

## Live scenes from Claude Terminal

The live scenes of the theme (`webview/src/theme/scenes/`, and the colours in
`webview/src/theme/sceneThemes.ts`) are from
[Claude Terminal](https://github.com/Sterll/claude-terminal), Copyright (C) 2026
Yanis Benyacine, under the GNU General Public License version 3, whose text is in
`webview/src/theme/scenes/LICENSE`. They were changed for AI Bridge on 2026-12-28.
Section 13 of both licences lets them be one program with AI Bridge.

## From a JetBrains plugin to a desktop app

AI Bridge began as a JetBrains plugin (Kotlin, a JCEF web view and a Node.js
backend). Version 0.13 moved it to a desktop application: a Tauri shell, a Rust
backend and the same React interface, in one process. The plugin, the Node.js
backend and the `ai-bridge` terminal launcher were retired with that move; the
last tree that has their source is commit `e74c71a` of the repository. Plugin
users keep the last plugin version, which gets no further releases.

The corresponding modified source is the commit of
<https://github.com/Birkankader/ai-bridge-desktop> that
`ai-bridge-desktop-<version>-source.txt`, alongside the installer, links to (older
releases supply it as a source zip). Keep this notice, LICENSE, and the matching
source available when sharing the distribution.
The desktop application has the identifier `com.birkankader.ai-bridge.desktop`;
the plugin used the plugin ID `com.birkankader.ai-bridge`. Both use the
settings directory (`~/.ai-bridge`). AI Bridge installs independently of upstream
versions and does not automatically migrate or remove their data. No upstream
sponsor, telemetry, announcement or update service is used; the application asks
only the GitHub releases of Birkankader/ai-bridge-releases for newer versions of
itself.

Build from this directory with Rust 1.88, Node.js and the pinned pnpm version
(Python 3 is needed for the source archive):

```sh
bash ./scripts/build.sh wv-install
bash ./scripts/build.sh wv-lint
bash ./scripts/build.sh wv-test
bash ./scripts/build.sh desktop-lint
bash ./scripts/build.sh desktop-test
bash ./scripts/build.sh desktop-build
```

The build requires no private upstream build keys, and no signing key (a key is
needed only to sign an update for publication). A fresh build fetches the Rust
crates and npm packages pinned by `desktop/Cargo.lock` and the pnpm lockfiles.
Release validation of the plugin era is recorded in
`docs/reports/AI_BRIDGE_0.1_TR.md`; the design of the desktop application is in
`docs/desktop/ARCHITECTURE.md`.

## Bundled fonts

The AI Bridge interface ships five typefaces, unmodified, from the
[@fontsource](https://fontsource.org) packages; Mona Sans and Martian Mono are
used only by the Ledger view (Settings > Appearance). Each is licensed under the
SIL Open Font License, Version 1.1; the license text is in
`webview/public/licenses/fonts-OFL.txt` and is served with the app at
`/licenses/fonts-OFL.txt`.

| Typeface | Used for | Package | Copyright |
|---|---|---|---|
| Literata | Claude's prose | `@fontsource/literata` 5.3.0 | Copyright 2017 The Literata Project Authors (https://github.com/googlefonts/literata) |
| Instrument Sans | interface text | `@fontsource/instrument-sans` 5.3.0 | Copyright 2022 The Instrument Sans Project Authors (https://github.com/Instrument/instrument-sans) |
| DM Mono | code | `@fontsource/dm-mono` 5.3.0 | Copyright 2020 The DM Mono Project Authors (https://www.github.com/googlefonts/dm-mono) |
| Mona Sans | interface text in the Ledger view | `@fontsource-variable/mona-sans` 5.3.1 | Copyright 2022 The Mona Sans Project Authors (https://github.com/github/mona-sans), with Reserved Font Name "Mona" |
| Martian Mono | code and the record in the Ledger view | `@fontsource-variable/martian-mono` 5.3.1 | Copyright 2020 The Martian Mono Project Authors (https://github.com/evilmartians/mono) |
