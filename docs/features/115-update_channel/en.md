# Update channel

Settings › Updates & about › Advanced › **Update channel** chooses where the app looks for new versions: **Stable**, the default, or **Beta**. The choice is global; a project's settings file cannot change it.

- **Stable** reads `https://github.com/Birkankader/ai-bridge-releases/releases/latest/download/latest.json`: the feed of the release GitHub marks Latest.
- **Beta** reads `https://github.com/Birkankader/ai-bridge-releases/releases/download/beta/latest.json` as well, the feed of the release tagged `beta`, and offers the newer of the two, so a stable release newer than the last beta still reaches you. The app derives the beta address from the stable one. The same key signs both, and the same checks apply.

A beta feed that is missing or broken costs nothing: the answer comes from the stable feed, and a check fails only when both do. Changing the channel withdraws the update on offer and asks the new channel. Going back to stable never downgrades: a beta newer than the latest stable stays installed until stable passes it.

## Releasing a beta

`bash ./scripts/build.sh release-desktop --notes <file> --beta`, then `bash ./scripts/build.sh release-desktop --publish --beta`. Every check of a stable release applies. The prepare run writes the beta feed only into `dist/release-<ver>.beta.feed.json`. The publish run makes `v<ver>` a prerelease with the setup, its `.sig` and the link to its source, never marked Latest, so the stable feed stays as it is; then it replaces the `latest.json` of the `beta` release with that feed (the first beta creates that release). The replacement deletes and then uploads, so for a moment the beta feed is missing and beta users get the stable answer. A stable `--publish` refuses a version prepared as a beta, and a beta `--publish` one prepared as stable. A tag is never reused, so a beta reaches stable only as a new version.
