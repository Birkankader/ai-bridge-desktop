# New defaults, and four switches that are always on

AI Bridge now starts the way it is meant to be used: on the built-in agent, without an approval
card for every step, with the computer at hand. Four switches that only ever helped are gone and
always on, and the switch that hid the bypass mode is gone too.

## What changed

| Setting | Default now | Before |
|---|---|---|
| Default agent for new chats | AI Bridge, also under a settings file that names no agent | Claude Code under such a file |
| Default input mode (today **Starting mode of external agents**) | Bypass permissions | Ask before edits |
| Command sandbox (Windows) | Off | On |
| Side model | The cheaper model the build names (`AI_BRIDGE_ORG_SIDE_MODEL`), else empty | Empty |
| Computer use | On | Off |
| Full control of the computer | On | Off |
| Respect .gitignore in Claude Code's @ list | Shown on when unset, which is Claude Code's own default | Shown off when unset |

Already on by default, and unchanged: the build's model (`AI_BRIDGE_ORG_MODEL`), **The model accepts images**,
**File checkpointing**, **Paginate chat history** and **Generate chat titles**.

A default applies where nothing was chosen yet. The app writes its whole settings file at every
save, so an install that has been used keeps the values it saved, and an existing provider profile
keeps its own side model and reasoning effort. A clean install, a new provider profile and a key
that was never written start from these. Every one of them can still be changed in Settings.

## Bypass permissions from the first message

A new chat starts in **Bypass permissions**: edits, commands and MCP calls run at once, each one
still recorded in the chat. What still asks in this mode is listed in
[Bypass permissions on the built-in agent](../081-bypass_permissions_on_the_built_in_agent/en.md).
The mode menu under the composer still offers Ask before edits and Plan for the chat you are in.

- **The built-in agent** starts every new or reopened chat in bypass. No settings file is read
  for it, so a repository cannot change the mode.
- **Claude Code** follows `permissions.defaultMode` in Claude's own settings when it names one;
  settings that name none now mean bypass. If you set Claude's `disableBypassPermissionsMode` to
  `disable` yourself, Claude Code chats start at Ask before edits, as that policy demands.

## Commands run with your own access

On Windows the command sandbox is off by default, so the built-in agent's commands run as they
always have on Linux and macOS: with your own file and network access. Git, builds and package
managers work on managed office PCs where the AppContainer blocked them. Settings › Permissions ›
**Command sandbox (Windows)** puts commands back in the AppContainer. A settings file
the app cannot read keeps the sandbox on. See
[Commands without the Windows sandbox](../124-commands_without_sandbox/en.md).

## The computer is the agent's

**Computer use** and **Full control of the computer** are on, on the All projects tab: a built-in
chat can take screenshots and use the mouse and keyboard without a card for each action, and the
blinking frame shows when it does. Turn either off in Settings › Computer & remote access. See
[The built-in agent can use your computer](../078-built_in_agent_computer_use_and_recovery/en.md).

Claude Code, OpenCode and DeepSeek read the same **Computer use** switch, so their chats now get
AI Bridge's computer-use MCP server too, as they did when you turned the switch on yourself. They
ask for its tools as for any MCP tool, by their own permission mode; **Full control** is a switch
of the built-in agent only. The server is the helper program the installer puts next to the app.
A build without it refuses to start such a chat and says so; turning Computer use off starts it
again.

## Always on, with no switch

- **Replay reasoning.** The model's earlier thinking goes back with the next request. GLM's
  preserved thinking uses it, and a gateway that does not need it ignores it. A gateway that
  answers HTTP 400 or 422 to a request carrying it gets the same request once without it, and
  that endpoint is sent no earlier thinking until the app restarts.
- **Cache markers.** Every request on the OpenAI-compatible protocol marks what the provider may
  cache, as requests on the Anthropic protocol always did. A gateway that answers 400 or 422 to
  the markers gets the same request without them, and that endpoint gets none until the app
  restarts. That first refusal costs one extra request.
- **Auto-resume after a usage limit.** A chat resumes by itself when its limit resets. **Toggle
  auto-resume on limit** in the `/` panel still turns it off for the chat you are in. See
  [Auto-resume on usage-limit reset](../019-auto_resume_on_limit/en.md).
- **Offer a new chat for an unrelated message.** The built-in agent may always ask **Start this in
  a new chat?**, and **Continue here** keeps the message where it is. See
  [Offer a new chat for an unrelated message](../125-offer_a_new_chat/en.md).

A value an older release saved for one of these (`replayReasoning` and `cacheMarkers` in a
provider profile, `autoResumeOnLimit` and `offerNewChat` in `~/.ai-bridge/settings.js`) is left in
its file and ignored.

## Removed: Disable bypass mode

Settings › Permissions no longer has **Disable bypass mode**, and searching for
"bypass" finds **Starting mode of external agents** instead. AI Bridge never writes Claude's
`disableBypassPermissionsMode`. If you set it yourself in `~/.claude/settings.json`, Claude Code
still honours it; the built-in agent does not read it.

## Honestly

Together these defaults mean that on a clean install nothing stands between the model and your
account: commands run with your access and without a card, and the agent can use your mouse and
keyboard. Restore undoes file edits, and what commands changed inside a Git work tree; it cannot
undo what happened on the screen or outside the project. For a chat whose work you want to approve
step by step, pick Ask before edits in its mode menu, and turn the sandbox on if commands should
stay in the project.

## What is not here

- No migration of saved settings: an install keeps what it saved before this release.
- The side model is one of the gateway the build is made for. On another gateway, clear
  the **Side model** row or pick one from that gateway's list; until then a title the side model
  cannot write stays the first words of the first message.
- Reasoning effort is not one of them any more. New profiles started at High up to version 0.98.0,
  which made even a short answer wait for the thinking; they start at **Default** again
  ([Request options](../106-gateway_models_and_request_options/en.md)).
- No change to the permission modes of OpenCode or DeepSeek, which follow their own.
