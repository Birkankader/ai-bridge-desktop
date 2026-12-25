# Goals: the built-in agent keeps working until a condition is met

An agent stops when it thinks a turn is done, which is often before the work is. With a goal you state the condition, and the agent keeps taking turns until it holds.

```
/goal all tests in the checkout module pass and the lint is clean
```

That sends the condition as a message and starts the first turn. After each turn the model answers one separate question: does the conversation show that the condition holds? If not, another turn starts, told why not, and this goes on for as long as it takes: **a goal has no limit on its turns**. A turn the goal started appears in the conversation as a small line that opens to what the agent was told, not as a message from you.

## While a goal runs

A line above the input shows the condition, how many turns it has used, and **Pause** and **Clear**. The same is available as commands:

| Command | What it does |
|------|------|
| `/goal <condition>` | Sets the goal and starts working on it. A new goal replaces the old one |
| `/goal pause` | No new turn starts until you resume. The turn that is running finishes |
| `/goal resume` | Goes on, starting a turn if nothing is running |
| `/goal clear` | Removes the goal |

## When it stops

- **Goal achieved:** the check says the condition holds. Its reason is in the conversation.
- **Goal paused:** the agent is blocked and needs you, its turns keep repeating with nothing new so another would change nothing (the check decides this, there is no count behind it), you stopped the turn, the turn failed, the provider refused the request (a revoked key or a missing model, say), the chat is in plan mode, a hook stopped the turn, or the permission mode you picked while it worked could not be saved (it then waits for you rather than going on after a crash with the permissions you took back). The line says why.

## When the provider is down

A goal does not stop for an outage. If the provider cannot be reached, answers that it is overloaded or rate limited, or breaks off in the middle of an answer, the line says **Goal waiting for the provider** with the error, and the goal tries again by itself: after 30 seconds, then a minute, doubling up to every 10 minutes, or later if the provider asked for that. **Resume** tries right away and **Pause** stops the waiting. Tries do not count as turns, and each one is a short failed turn in the conversation, so a long outage leaves a row of them.

The wait lives in the running app. After the app starts again, or after **Restart backend** in the `/` panel, a goal that was waiting or working goes on by itself in the mode of its last turn, unless it was left for more than a day: then it is paused and waits for you, whether it was waiting or working.

A usage quota that has run out looks like a rate limit from here, so the goal keeps waiting for it rather than pausing.

A check whose answer cannot be read is asked once more, and if it still cannot be read it counts as not met: it is never taken for success, and it does not stop the work. A check reply that arrives broken, empty or cut off is asked again the same way; if every try comes back like that, the goal waits as in an outage, with **Goal waiting for the provider**, and checks again later instead of pausing.

A goal that ran out of turns in an earlier release still shows that way, and **Resume** carries on with it.

A message you send while a goal is active is handled first, and the goal goes on after it. Approvals work as they always do: a turn waiting for you waits, and a goal never approves anything.

## Good to know

- Nothing limits what a goal spends but you. A condition that can never hold keeps taking turns until the check calls it blocked or you press **Pause**, and every turn counts toward your usage, so write a condition that can be met.
- The check is one extra request per turn, on the same model the chat uses, and it counts toward your usage. It sees the conversation, with no tools, so it can only judge what the agent has shown. Asking for evidence in the condition helps: "...and show the test output".
- The goal belongs to the chat and survives a restart.
- A branch of the conversation takes along the goal as it stood at that message. One still active there arrives paused, so making a branch starts nothing: **Resume** starts it in the branch, on its own turn count. A branch cut before the goal was set has no goal.
- Goals are for the built-in agent. On other agents `/goal` goes to that agent as usual.
