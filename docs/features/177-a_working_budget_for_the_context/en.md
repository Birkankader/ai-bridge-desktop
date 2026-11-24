# A working budget for the context

The built-in agent summarizes a long chat on its own before the model's window fills up. Until now it waited until a request reached 75% of the window. With `GLM-5.3-Flash` the window is 1,000,000 tokens, so a chat could grow to 750,000 tokens a request before anything happened. A model reads such a long history worse well before its window is full, and every request carries all of it.

Now there is a **working budget**: the automatic summary starts when a request reaches it, or at 75% of the window if that comes first.

## What changes

- **The default is 200,000 tokens.** A chat on `GLM-5.3-Flash` is summarized at about 200k tokens instead of 750k. Requests stay smaller, and the model works from a history it can follow.
- **A smaller window still wins.** On a model with a 128k window, the summary starts at 75% of it as before, because that comes first.
- **It works without a known window.** If the app does not know a model's window, the working budget alone decides when to summarize. Before, such a chat was summarized only after the provider refused a request as too long.

## Changing it

Settings › Agents & models › **Working budget (tokens)**, under Model capabilities. Type a number between 16,000 and 2,000,000 and leave the field; it is saved for the active profile. Empty means the default. Under the field the app shows the budget in use and whether it is the default or your own.

A larger budget keeps more of the chat word for word and costs more per request. A smaller one summarizes sooner.

## What stays the same

- The summary itself is the same summary as before: the same checks, the same journal, the same evidence.
- A chat is summarized at most once a turn, and a provider that refuses a request as too long is still answered by a summary.

## Where it lives

`chat::context_budget` (`compact_at`) and `native::config::working_budget`, profile field `compactAt` in `~/.ai-bridge/native-provider.json`; see "Working budget" in [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md).
