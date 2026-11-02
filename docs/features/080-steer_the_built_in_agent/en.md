# Send a waiting message now on the built-in agent

A message you send while the agent is working waits in the queue above the input. **Send now**, in the row's **…** menu, stops the agent from waiting for the end of its turn: the built-in agent gives up the reply it is writing and reads your message at once.

## What happens

- **A reply being written stops at once.** Its text stays on the screen, but the model does not read it later, the same as with Stop.
- **A running tool finishes first.** If the model asked for several tools in one reply, all of them run, and a card waiting for your approval still waits for your answer. The agent reads your message right after them.
- **A delegated task's result comes first.** While a child task has a result the model has not seen, the message goes on waiting.
- **Your message starts ahead of the others.** Other messages in the queue stay where they are and run after it.
- **A goal goes on.** The turn you interrupted is not judged against the goal. The check runs after your message's turn.

## What it does not do

- A message that starts with `/` cannot be sent now. It waits for its turn.
- **Stop** still ends everything: the running turn and every waiting message, including one you just sent now.

## How it differs from Claude Code

Claude Code takes a steered message into the turn it is already running. The built-in agent ends that turn and starts your message as the next one, so a message can carry attachments, and a checkpoint, a fork or a compaction treats it like any other message. What you see is the same.
