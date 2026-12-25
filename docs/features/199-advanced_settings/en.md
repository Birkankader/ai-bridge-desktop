# Rows for experts fold into an Advanced box

Some settings pages had grown long, and most of what made them long were rows few people ever change: request
headers, the working budget, a command's environment, the colours of single elements. They are still on the same pages,
but folded together in one **Advanced** box at the foot of the page. Nothing was removed, renamed or reset.

## What you see

Under a page's other boxes there is one line, with the names of what is inside under it:

> › **Advanced** 8 settings
> Summaries use the side model · Embedding model · Working budget (tokens)…

Click it, or press Enter or Space while it has the focus, to open the box; click it again to fold it. The number says
how many settings it holds. On **Agents & models** each agent has its own box, so opening AI Bridge's leaves Claude
Code's folded.

The app remembers which boxes you left open, for every window of the app on this computer. It is not in your settings
and nothing is sent anywhere.

## What is folded

| Page | In the Advanced box |
|---|---|
| Agents & models, AI Bridge | Summaries use the side model, Embedding model, Working budget, Command environment variables, Subagents at once, Request headers, Extra request body, Per-chat cache key |
| Agents & models, Claude Code | Claude Code models that can't see images, Claude Code images through `/v1/chat/completions`, `CLAUDE_CONFIG_DIR`, File checkpointing, Respect .gitignore in Claude Code's @ list |
| Chat & notifications | Auto-scroll resume distance, `fileSuggestion`, Paginate chat history |
| Tools & MCP servers | Load tools when needed, Web page and shader tools for external agents |
| Appearance | Line spacing, My messages color, Dot color |
| Voice control | The wake word, how it stops and goes on, how the bar and its drawings look, your instructions, the provider profile, the live model, and the token and money limits |
| Updates & about | Check for updates on start, Update channel, Developer tools, System details |

What a new install needs stays in sight: the provider, protocol, endpoint, API key, sign-in, model and **Test
connection**, the side model, the speech-to-text model, the context window, image input, reasoning effort, the system prompt and
Claude Code's CLI path. Nothing on **Permissions** is folded: what an agent may do without asking is never out of sight.

The **Execution** and **Advanced request options** boxes of AI Bridge are gone, because their rows moved into the
Advanced box. The system prompt, the one row that stayed, is in a box of its own.

## Search still finds them

Search finds a folded row like any other, by its name, its description or its key (`extraBody`, `compactAt`). Its
result says where it lives, for example **Agents & models › AI Bridge › Advanced**, and opening it opens the box and
puts you on the row. That opening is for that visit only: the box is folded again the next time, unless you opened it
yourself. Typing **advanced** (or **gelişmiş**) lists every folded row.

## Good to know

- A field you are typing in saves when you fold its box, just as when you click elsewhere.
- Switching between **All projects** and **This project** keeps a box you opened open.
- See [Every setting is findable](../061-findable_settings/en.md) for the search and
  [Agents & models](../075-agents_and_models/en.md) for the agent switch.
