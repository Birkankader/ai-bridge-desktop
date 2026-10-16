# AI Bridge local browser launcher

The optional `ai-bridge` shell launcher uses the same independent backend as the JetBrains plugin. It uses `~/.ai-bridge`, `AI_BRIDGE_*` environment variables, the `ai-bridge-auth` control protocol and port 19846 by default.

There is no default release repository or remote installer. No upstream download occurs when a repository is unconfigured. Use the browser build directly with `bash ./scripts/build.sh be-preview`, or place a locally built runtime in the launcher's cache. A publisher may explicitly configure `AI_BRIDGE_RELEASE_REPO` only after publishing their own compatible release assets.

Build the local browser runtime with `bash ./scripts/build.sh standalone-tgz` after the backend and WebView builds. `bash ./scripts/build.sh ai-bridge-cli-tgz` packages this launcher. These commands produce local archives; they do not install or publish them.

Claude provider authentication remains separate from this launcher's control token. GNU AGPL v3; see COMMUNITY_NOTICE.md and LICENSE for the distribution's legal notices.

Process ownership is isolated from other applications: `list`, `stop`, and runtime replacement require a AI Bridge runtime path or the AI Bridge `/version` application ID. An occupied foreign port is refused. Relative development launches are recognized through that HTTP identity; absolute development entries can also use an explicit `AI_BRIDGE_PROJECT_ROOT`. Auth secrets stay at `~/.ai-bridge/auth-secret`, matching the native plugin, even when `XDG_CONFIG_HOME` is set.
