# A built-in chat runs until you stop it

A turn of the built-in agent now has no limit of its own. Give it a long job and leave it: it goes on through outages and rate limits, and through any number of full contexts, for as long as the work takes. **Stop** ends it at any moment.

Its tool steps are also drawn together now, the way Claude Code draws them.

## What no longer stops a turn

- **The request budget is gone.** "The turn reached its model-request budget" no longer appears, and the Execution setting for it is gone from Settings. A profile that has a value keeps it in its file, where it limits nothing.
- **A provider that is down or busy.** A failed connection, a broken stream, HTTP 429, 402, 403, 5xx and an error the provider reports in its stream are all tried again, as often as it takes, with the same growing waits as before. A wait the provider asks for is never shortened. The chat shows one line with the current attempt, which goes away when the reply comes.
- **A full context.** The chat is summarized and goes on, again and again. If there are no earlier turns to summarize, as in one long turn, the summary covers the older steps of the turn itself. Your request stays word for word, and about a quarter of the most recent work stays as it was.
- **A running subagent during that summary.** The turn waits for its subagents first, and their results are part of what gets summarized.
- **A reply cut off by the output limit.** It is asked to go on in smaller steps as many times as it takes.
- **Invalid tool calls.** The model is told what was wrong, however many times that happens. A model that reuses a tool call ID from an earlier reply gets a new ID for it.
- **Subagent limits.** A subagent has no limit on requests or tool calls unless the main chat sets one, and one turn can start up to 1,024 of them. At most 2 still run at once.

## What still ends a turn

- **Stop.** It also ends any wait, and it works from the moment you send: a turn stopped before it has asked the model anything ends without asking it. Before, a Stop in the first moment of a turn could be lost, and the turn then ran to its end. Stop also no longer waits for the turn's starting snapshot of your Git folders ([Restore undoes what commands changed](../104-restore_undoes_commands/en.md)); a turn stopped before that snapshot changed nothing, so it takes none.
- **A refusal that waiting cannot change.** HTTP 400, 401, 404, 405, 413, 415, 422 and redirects. A wrong key or model name would fail the same way forever, so the error is shown at once. Fix it and send a message.
- **A request that is too big with nothing left to summarize**, such as one single attachment larger than the model's whole window, or a summary the model could not write in a usable form.
- **A limit you asked for.** A goal you pause, a limit the main chat gives one subagent, and a [Stop hook](../072-hooks/en.md) that blocks more than eight times.
- **A subagent's single request over 2 MiB.** The subagent stops and keeps its work, and the main chat can start another one that goes on from there.

## What this costs

Nothing stands between a long turn and your provider's bill now. A model that keeps working keeps spending until the work ends or you press **Stop**, so use the limits your provider offers if you need a ceiling.

A wrong endpoint address looks like an outage from here, because nothing answers. The chat keeps waiting and says so, rather than giving up.

This is the built-in agent only. Claude Code, OpenCode and DeepSeek chats keep the recovery of their own command line tools.

## Tool steps

Consecutive tool steps are one line that counts up as the agent works, such as **Read 3 files, edited 4 files, ran 2 commands** with **2 failed** beside it when something failed.

- A file read in many pages counts as one file.
- The line stays folded while the agent works and when a step fails. Click it to see every step, with its output and timing.
- A step on its own stays its own row.
- A question for you, such as an approval, appears above the composer as before, so a folded line never hides it.
