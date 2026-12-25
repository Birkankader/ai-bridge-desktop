# A reply that ends the turn too early

The built-in agent's turn ends when the model answers without calling a tool. Two kinds of answer ended it when the model did not mean to stop, and the chat then sat there as if the work were done.

Now the app notices both and asks the model to go on.

## What changes

- **A tool call written as text is sent back.** Some models now and then write their tool call into the answer in their own markup, such as `<tool_call>read_file …</tool_call>`, instead of making the call. Nothing ran, and the markup was shown as the answer. Now the model is told that no tool ran and is asked to make the call properly, or to answer in plain words if it is done. This happens at most twice in one turn; a third such answer ends the turn as before.
- **Open steps of the turn's plan are shown once.** When the agent recorded a plan in this turn and stops while steps of it are still open, it usually said what it would do and did not do it. It is now shown the open steps once and asked to go on with them, or to say which one waits for you or is no longer needed.
- Each nudge appears in the chat as a short message, like the other automatic continuations, and **Look at a turn step by step** in the chat's ⋮ menu names why it was sent.

## What does not change

- Markup inside a code block or inline code is an example, not a call, and is left alone.
- An answer that **ends with a question** to you ends the turn: an open plan may well wait for your answer.
- **Plan mode** is left alone, because a plan's steps are all open there by design.
- A plan from an **earlier message** never holds up a later one.
- A **delegated task** is not shown its plan; its final report has its own reminder.
- A `Stop` hook still runs when the turn ends and can still ask for more.

## Where it lives

`native/early_stop.rs` and the turn loop in `native/mod.rs`; see "A reply that would end the turn too early" in [NATIVE_RUNTIME.md](../../desktop/NATIVE_RUNTIME.md).
