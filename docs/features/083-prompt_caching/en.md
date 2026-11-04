# The built-in agent reuses the provider's prompt cache

Every request of a chat sends the whole conversation again. A provider can serve the part it has already seen from its cache, usually at a fraction of the price and much sooner, but only when that part is exactly the same as last time. The built-in agent now keeps it the same.

## What changes for you

- **Anthropic Messages profiles use the cache.** Until now the built-in agent asked for no caching on this protocol, so every request paid full price for everything. It now marks the tools, the system prompt and the end of the conversation, and each request reads what the one before it wrote.
- **Every protocol benefits from a steadier prompt.** OpenAI-compatible providers such as DeepSeek cache by themselves, and they lost that cache whenever the start of the prompt changed:
  - **Updating the plan** no longer changes the start of the prompt. The agent's own `update_plan` calls are already in the conversation; a plan only stays pinned once a summary has covered it.
  - **Computer use** stops sending old screenshots five at a time instead of one at a time. The model sees between three and seven screens instead of always three, and the conversation stays the same between those steps.
  - **A package's `AGENTS.md` or `CLAUDE.md`** stays in the prompt for the rest of the chat once the agent has worked in that package. It used to leave at the next turn and come back when the agent touched the package again.
  - **The date** moved to the end of the environment, so a new day no longer changes the lines behind it.
- **Hook context and interruption notices stay in their place in the conversation** on Anthropic profiles, as labelled text. They used to move into the system prompt, where each new one changed the prompt in front of the whole history.

## See whether it works

Open **Compact conversation** from the conversation tools and expand **Technical details**. Under the last provider request a new line says how many input tokens came from the provider's cache. It appears only when the provider reports this. The number should grow as a chat goes on; if it stays at zero over several requests in a row, the provider is not caching this prompt.

## What to keep in mind

- **The cache lives for about five minutes on Anthropic profiles.** Each request renews it, so a working turn keeps it warm. If an approval card or your next message waits longer than that, the next request writes the cache again. A write costs a little more than a normal request (1.25 times the input price), and a read much less.
- **A short prompt is not cached.** Each model has its own minimum, between 512 and 4096 tokens depending on the model; below that the provider says nothing and charges the normal price.
- **Some things still restart the cache**, because they change what the model must know: another model, another permission mode, a different tool list, an edited rule file or system prompt, a package's rules arriving for the first time, and a summary of the conversation.
- **The input token count on Anthropic profiles now includes cached tokens.** It is the size of the prompt, so the context bar and automatic compaction go on working from the real size. It is not what you are billed for.
- **A gateway that refuses the cache markers keeps working.** If a request with them gets HTTP 400 or 422, the same request goes once without them; if that succeeds, the app sends no markers to that endpoint for an hour and then tries them again, so one bad answer does not cost the cache until a restart. When several options were left out one after another before a request went through, only the last one, whose removal got the answer, is remembered; the others are sent again at once.
- **A chat started before this release** has its plan pinned only if a summary already covered it. Its older summaries stay valid; nothing in a chat's history is rewritten.
