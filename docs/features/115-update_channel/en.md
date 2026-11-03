# Update channel

Settings › About & diagnostics › **Update channel** chooses where the app looks for new versions: **Stable**, the default, or **Beta**. The choice is global; a project's settings file cannot change it.

- **Stable** reads `https://birkankader.com/apps/ai-bridge/latest.json`, as it always has.
- **Beta** reads `https://birkankader.com/apps/ai-bridge/beta/latest.json` as well and offers the newer of the two, so a stable release newer than the last beta still reaches you. The same key signs both, and the same checks apply.

A beta feed that is missing or broken costs nothing: the answer comes from the stable feed, and a check fails only when both do. Changing the channel withdraws the update on offer and asks the new channel. Going back to stable never downgrades: a beta newer than the latest stable stays installed until stable passes it.

## Releasing a beta

`bash ./scripts/build.sh release-desktop <website-checkout> --notes <file> --beta`, then `... --publish --beta`. Every check of a stable release applies. The feed written, checked and published is `beta/latest.json`, the public `latest.json` must stay untouched in that run, and a stable `--publish` refuses while a beta feed is staged. A beta's folder is an ordinary `<ver>/`, so it reaches stable as a new version.
