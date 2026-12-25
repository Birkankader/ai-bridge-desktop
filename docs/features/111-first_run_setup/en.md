# First-run setup of the built-in agent

On a clean install the app offers a short setup, so the first thing you meet is not a connection error. It is on the
welcome screen of a new chat on the built-in agent, and it opens as a dialog from the first screen and from the Guide.

Last updated 2026-11-26.

## The steps

1. **Endpoint.** The full chat URL of your gateway, or a known provider's by one click. A URL ending in `/messages` uses the Anthropic protocol; any other uses the OpenAI-compatible one.
2. **API key.** Saved together with the endpoint, the same way as in Settings: in Windows Credential Manager on Windows, never shown again.
3. **Model.** The list comes from your gateway, without the models the profile uses for code search and speech. If the gateway cannot give one, its own words are shown and the build's own model, if it has one, stays in the field, where you can change it. **Send a test request** saves the model and reports what the gateway answered. The test is optional, and **Done** finishes.

**Skip for now** is on every step and never waits for a request in progress.

## An organization's gateway is already filled in

In a build made for an organization (`AI_BRIDGE_ORG_GATEWAY`, see "Organization builds" in `AGENTS.md`), a new profile
starts on that organization's gateway. When that is still the address, the setup does not ask for it again: it starts
at the key, as **Step 1 of 2**, with a line that names the gateway (**Gateway: gateway.example.com**) and a **Change**
button beside it. The model is **Step 2 of 2**. A build for no organization has no gateway, and the setup starts at the
endpoint.

**Change** shows the endpoint step with the address in it. From then on the setup counts three steps, and **Back** on
the key goes to the address. An address you typed yourself, or none at all, starts at the endpoint as before.

## Where it opens

- **The welcome screen of a chat on the built-in agent**, by itself, on an install where no profile has a key or an
  endpoint you typed. The organization gateway's address alone is no setup, so the setup is still offered. It is not shown
  to a Claude Code, OpenCode or DeepSeek chat, or to anyone with a profile, even an unfinished one.
- **The first screen** (no project open yet): **Set up the agent** on its **Connect the built-in agent** card opens the
  setup in a dialog over that screen, so you stay where **Open a folder…** is. When the dialog closes the screen
  asks again whether the agent is connected, and the card goes once it is.
- **The Guide**: the **Connect a model** topic's button opens the same dialog. While new chats start on another agent,
  it opens Settings › Agents & models instead.

The dialog closes with **Done**, **Skip for now**, Escape or a click beside it. The key you typed is never kept.

## It does not come back by itself

After **Done** or **Skip for now**, wherever you were, the welcome screen does not offer it again: `nativeSetupClosed`
in `~/.ai-bridge/settings.js` remembers that, and a project's settings file cannot change it. If skipped, a chat on the
built-in agent keeps its **Set up the built-in agent** button and the first getting-started step, which open the setup
again; the first screen's card and the Guide open it again as well.

If you leave during the model step, the endpoint and key are already saved, the profile works with the model shown,
and the setup is not offered again.
