# A plan that stays, and a short reminder

## The plan is a file

In plan mode the built-in agent saves its full plan as a document of the chat. It stays readable after the conversation is summarized, after a restart, and in a fork made after it was saved. The short list of steps above the message box works as before.

## What the agent is reminded of

A request carries one short reminder when the chat has messages of yours in the queue, plan steps still open, or a saved plan that a summary has hidden. It is rebuilt for each request and is not part of the chat's history.

## What to keep in mind

- The agent reads the plan and writes it only as this chat's document. It takes no path and needs no approval.
- A plan has at most 64 KiB, and saving replaces the one before.
- The reminder counts queued messages and does not show their text.
- A delegated task has no plan document of its own.
