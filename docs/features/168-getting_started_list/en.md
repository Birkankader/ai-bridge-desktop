# A getting-started list on the welcome screen

The welcome screen of a new chat now has a short list of first steps. It shows how far you are,
names the next step and takes you to it. Each step is ticked when the app sees it done, and the
list goes away when the last one is.

It is the third part of the same work as the [Guide](../166-guide/en.md) and
[What's new after an update](../167-whats_new_after_an_update/en.md): the guide is the place to
look things up, and this list is the nudge to try the first few.

## What you see

One line under the starter buttons, for example:

> **2 of 5** · Next: Send your first message ›

- The **next step** is a button. It does what the step says (see below).
- The **arrow** opens all five steps, with the done ones ticked. Any step that is not done is a
  button there too.
- The **X** hides the list for good.

With the steps opened, the welcome screen scrolls when the window is too short for it.

## The five steps

| Step | It is done when | The button |
|---|---|---|
| Connect a model | the built-in agent has an endpoint, a key and a model | opens the setup on the welcome screen, starting at the key while an organization build's gateway is still the address ([First-run setup](../111-first_run_setup/en.md)) |
| Open a project folder | a window has been in a project folder | opens the folder picker, then a chat in that folder |
| Send your first message | a folder you are in has a chat | puts an example into the message box, unsent |
| Ask for a plan before anything changes | you have picked Plan mode once | switches this chat to Plan mode |
| Start a job with a team | you have picked a team once (the **Team** button of the message box, there once you have a team, or **Start a chat** on a team) | opens the Teams tab of **Subagents & skills** |

A step that was done stays done: moving to another folder does not untick it. The first one is the
exception, because it is read from the connection each time; a profile that lost its key shows the
step again.

Pressing a button is not doing the step. **Send your first message** is ticked when a chat exists,
not when the example lands in the box.

## Who sees it

- A chat on the **built-in agent**. Another agent has its own first steps.
- Someone who has used the app for a while sees it too, with what they have already done ticked:
  often three of five, and the two left are the ones worth a look.
- It is not shown while the first-run setup card is up.

## When it goes away

When all five are done, or when you press the X. It does not come back after either. What it
remembers is kept on this computer, for all windows of the app; it is not in your settings, and
nothing is sent anywhere.

## Not in this version

- No way to bring the list back after closing it.
- The list is the same for everyone: it does not change with the subagents, teams or integrations you
  have set up.
