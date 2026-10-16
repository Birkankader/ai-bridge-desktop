# Acme local browser launcher

The optional `acme` shell launcher uses the same independent backend as the JetBrains plugin. It uses `~/.claude-code-for-acme`, `ACME_*` environment variables, the `acme-auth` control protocol and port 19846 by default.

There is no default release repository or remote installer. No upstream download occurs when a repository is unconfigured. Use the browser build directly with `bash ./scripts/build.sh be-preview`, or place a locally built runtime in the launcher's cache. A publisher may explicitly configure `ACME_RELEASE_REPO` only after publishing their own compatible release assets.

Build the local browser runtime with `bash ./scripts/build.sh standalone-tgz` after the backend and WebView builds. `bash ./scripts/build.sh acme-cli-tgz` packages this launcher. These commands produce local archives; they do not install or publish them.

Claude provider authentication remains separate from this launcher's control token. GNU AGPL v3; see COMMUNITY_NOTICE.md and LICENSE for the distribution's legal notices.

Process ownership is isolated from other applications: `list`, `stop`, and runtime replacement require a Acme runtime path or the Acme `/version` application ID. An occupied foreign port is refused. Relative development launches are recognized through that HTTP identity; absolute development entries can also use an explicit `ACME_PROJECT_ROOT`. Auth secrets stay at `~/.claude-code-for-acme/auth-secret`, matching the native plugin, even when `XDG_CONFIG_HOME` is set.
