# The built-in agent can ask you a question

When a task has a real fork that only you can settle, the built-in agent can now stop and ask, instead of guessing. You get the same question card as with Claude Code.

## What changes for you

- **A question card above the composer.** Each question has two to four options, some allow several choices, and you can always type your own answer instead.
- **The turn waits, it does not end.** Your answer goes straight back to the agent, which goes on from there.
- **Reloading is safe.** A question that is waiting comes back when you reload the window, as long as its turn is still running.
- **Cancel stops the turn**, the same as for any other question card. Stopping the turn also ends the wait.

## What to keep in mind

- **A goal with nobody there never hangs.** If a goal is running and no window has the chat open, the agent is told to decide by itself and to say what it assumed. If you leave while a card is open, the card waits about half a minute, so a reload does not count as leaving, and then the agent decides by itself too.
- **Plan mode can ask.** Asking is not an action, so it is allowed while the agent only reads.
- **A child chat does not ask.** Its parent gives it what it needs, and its cards are answered from the parent's task control.
- **A question grants nothing.** Your answer is text for the agent, and every edit or command it leads to still asks for approval as usual.
