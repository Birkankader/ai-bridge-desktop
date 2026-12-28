# One kind of tabs

## What's new

**The app's rows of tabs now look and work the same everywhere.** The rail's Chat and Code switch, the Issues
and Pull requests of **Jira & PRs**, a pull request's sections, the side dock's panels, the scope and agent
switches in Settings, the agent choice of the MCP servers in Settings, the questions of a question card and
the tabs of **Subagents & skills** each drew their tabs their own way. They now share three looks:

- **A switch**: a sunken track with the chosen view raised on it, for two to four views of one place. Where the
  tabs share the row (the rail and **Jira & PRs**), the raised key slides from one to the other.
- **A row of panels or pages**: words on the surface, the chosen one on a darker one.
- **Steps of one form**: a line under the chosen question.

## The keyboard

Every row of tabs now works the same way from the keyboard, where most of them did not before:

- **Tab** goes to the chosen tab and **Tab** again leaves the row, instead of stopping on every tab.
- **Left** and **Right** move along the row (in the reading direction, so they swap in right-to-left), wrapping
  round at the ends; **Home** and **End** go to the first and the last.
- Moving along a row chooses as it goes, except where choosing does real work: the side dock's panels start a
  shell or a `git status` the first time they open, and the Chat and Code switch moves the window. There the arrows
  only move the focus, and **Enter** or **Space** chooses.
- A tab that cannot be chosen right now, such as **This project** with no project open, is skipped.

## Good to know

- No tab was added, removed or renamed, and what each one shows is unchanged.
- **Subagents**, **Skills** and **Teams** stay links, because each is a page of its own; they only take the look.
- The terminal panel's shell tabs and the [open chats](../237-chat_tabs_your_turn_and_commands/en.md) in the top bar, each with its own close button, keep their own rows.
