# Agents & models: one settings page, and a chat that says which agent it runs on

Settings had two pages for one question. **Model & connection** set up the built-in agent, **External agents** held mostly Claude Code's settings, and it was not clear which page you wanted. They are now one page, **Agents & models**.

## One page, one agent at a time

At the top is **Default agent for new chats**. Under it is a switch with the agents: **AI Bridge**, and **Claude Code**, **OpenCode**, **DeepSeek Harness** and **Codex** when they are found on this computer or are your default; **Set up another agent** after it leads to the rest ([Agents that are not installed](../200-agents_not_installed/en.md)). The page shows the settings of the agent chosen there and nothing else.

- **AI Bridge**: provider profiles, the connection, helper models, model capabilities and the system prompt, with the request options, the working budget and the other rows for experts folded in an **Advanced** box ([Advanced settings](../199-advanced_settings/en.md)).
- **Claude Code**: the default model, model sync, version, CLI path, the terminal it opens in and the API connection, with image support, `CLAUDE_CONFIG_DIR`, file checkpointing and `.gitignore` in Claude Code's @ list in its **Advanced** box. Whether it is installed is shown only while it is not found or something is wrong with it.
- **OpenCode**, **DeepSeek Harness** and **Codex**: whether it is installed, where it is, install or update.

The switch opens on your default agent and follows it when you change it. Looking at another agent changes nothing. Search still finds every setting whichever agent is showing, and opening a result goes to that agent.

Old links and restored windows that name `/settings/agents` or `/settings/claude-code` open this page.

## Setting up a connection

- **Provider** is new, and it is the shortest way in. Pick OpenAI, Anthropic, OpenRouter or DeepSeek and the protocol and endpoint fill in. It reads back from those two values, so typing another URL turns it to **Custom**. It never touches your model. It keeps your API key too, and says so, because a key from one provider will not work at another.
- **Protocol can be changed at any time.** It used to refuse the change without saying why when the endpoint was empty or did not end in `/messages`, so the selection just jumped back. Now the choice is saved. An endpoint with a known path follows it (`/chat/completions` and `/messages` swap). A custom URL stays as you wrote it, with a warning under it, and chats on that profile will not start until it ends in `/messages`.
- **Endpoint URL** describes and suggests the URL of the protocol in use.
- **A failed save says why.** Under the field you see the reason the app gave, not only "Could not save".
- **Test connection** says what it is waiting for when it cannot run.

## A chat says which agent it runs on

A chat keeps the agent it started on. That is on purpose: your Claude Code conversations stay Claude Code conversations after you choose AI Bridge as the default. Until now nothing on screen told you so, and a chat that said "Ask Claude" and listed Claude models looked like the setting had not worked.

- When the chat on screen runs on another agent than a new chat would start on, a line above the input says so, with a **New chat with …** button. Close it and it stays closed for that chat until the window reloads.
- In the sidebar, those chats have two letters for their agent at the end of the row, such as **CC** for Claude Code, and its name in the tooltip.
- A built-in agent chat with no model yet shows **Choose a model** in the input, which opens the model picker. It used to show nothing there.
- With several provider profiles, a new built-in agent chat now starts labelled with the model of the active profile rather than whichever profile was listed first.

## The open chat stays in the sidebar

The chat on your screen always has its row, as in Claude Code. Closing its environment leaves that one row showing, and a chat older than the part of the list that has loaded is fetched until it is there. See [Environments](../073-environments/en.md).
