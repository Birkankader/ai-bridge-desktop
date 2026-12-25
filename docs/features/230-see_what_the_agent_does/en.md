# See what the agent does, while it does it

A working chat used to read like a timesheet: **Thought for 2s**, **Read 4 files, used 1 tool**, **Thought for 8s**, **Ran 3 commands**. It said how much was done, not what. Now you can follow the work without opening anything.

## Every step has its own line

Steps that follow each other are still one card with a count at the top (**Read 4 files, searched 1 time**), but the card is open. Under the count, each step says what it read, searched, changed or ran, and what came of it: how many lines, how many results, or the error.

- A click on the count folds the card, and the chat remembers that.
- A card with more than eight steps shows the latest ones. **Show 8 earlier steps** brings the rest back, so a long run does not push the chat away.
- A step that failed is open, as before, with its error.

## A command shows how it ended

Under a finished command are the last three lines it printed, with how many came before them. A click opens the whole output. A command that printed nothing has nothing under it.

## A thought says what it was about

Under **Thought for 8s** are the last sentences of that thought, usually what the agent decided to do next. While it is still thinking you see the last three lines as they are written. A click opens the full text of the thoughts in the chat, and another click closes it. The words are the model's own, so they can be in another language than yours.

## The line at the bottom names the work

The line under the reply no longer says **Thinking…** all the time. It names the step that runs now (**Running mvn test…**), says how many run at once (**3 steps running…**), or says that the reply is being written.

## The agent says where it is

The built-in agent was told not to talk between its steps. It is now asked for one short sentence when it starts a part of the work, changes direction or finds something that matters, such as *The build fails on a certificate, so I am checking which trust store Gradle uses.* The sentence comes in the same message as the steps, so it costs no extra round trip. How often a model does this differs from model to model.

If you edited **Settings › Agents & models › System prompt**, your own text is used and does not have this. **Restore default** brings it in.

## Where it applies

The steps, the command output, the thoughts and the bottom line are the same for the built-in agent and for the other agents, as far as an agent shares them. The sentences between steps are asked only of the built-in agent. The **Ledger** chat layout already draws each step as its own line; there you get the thoughts and the bottom line, and a command's output still opens on a click.

See also [A quieter, more readable chat screen](../063-chat_readability/en.md).
