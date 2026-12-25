# What fills the context, and how many turns are left

A chat on the built-in agent can run for days, and the question that matters on day three is not
only "how full is it?" but "full of what, and for how long?". The context label in the composer
already showed how much of the window is used and how much of the last prompt came from the
provider's cache. Hovering it now also shows what the last prompt was made of and roughly how many
more turns fit before the chat is summarized.

## What the card shows

Hover the ring and percentage beside the send button:

- **How much is left** before automatic summarizing, as before.
- **About N more turns like the recent ones, then it is summarized.** The app looks at how much the
  context grew in the last few finished turns since the last summary (up to five) and divides the
  room left by that average. Right after a summary, or in a new chat, there are not two finished
  turns to compare yet, and the line is not shown. When the next turn will summarize first, the card
  says **It will be summarized when the next turn starts.**
- **Tokens used** and the **cache share**, as before.
- **The last prompt, split by size (estimate)**, one row per part with its tokens, its share and a
  bar of its own:
  - **System prompt and notes**: the agent's instructions (or your own system prompt from Settings)
    and the short notes the app adds to each request, such as today's date and the current mode.
  - **Rules, skills and environment**: your project's rule files, the installed skills and the
    environment description, set when the chat's context started.
  - **Tool definitions**: what the model is told about every tool it may call, MCP servers' included.
  - **Summary of earlier turns**: the summary that replaced older turns, once the chat was summarized.
  - **Conversation**: what you wrote and what the model answered.
  - **Earlier thinking**: the model's reasoning sent back with its earlier replies. A Messages API
    profile does not send it, so the row does not appear there.
  - **Tool calls and results**: the calls the model made and what the tools returned, usually the
    largest part of a long coding chat.
- **It also holds N images**, when the prompt carries any.

Only parts that are in the prompt are listed. The card ends with **Summarize now…**, which opens the
same step as typing `/compact`.

## How the numbers are made

The provider counts the tokens of the whole request and says nothing about its parts, and the app
does not run your model's tokenizer. So the request the chat just sent is measured part by part in
bytes, and the provider's own prompt count is split between the parts in that proportion. The total
is exactly what the provider reported; the split is an estimate by size. An image's encoded bytes
say nothing about what it costs, so images are counted, not measured, and their tokens end up spread
over the text rows.

The turns-left estimate uses the same count the automatic summary uses (prompt plus reply of the
last request against the threshold), so it reaches zero where summarizing begins. A turn that
suddenly reads many large files can use up several "turns" at once: it is an estimate from the recent
past, not a promise.

The card is updated after every model reply in a turn. Nothing is stored for it and no request is
made to compute it. As before, there are no prices: the app shows tokens only
([Token usage of the built-in agent](../098-token_usage/en.md)).

## Where it applies

Chats on the built-in agent. Chats on Claude Code and the other external agents keep the label as it
was, because those programs do not send the request they built.
