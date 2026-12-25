# Guide

A **Guide** page inside the app: what AI Bridge can do, each thing named by the job you want
done ("Ask for a plan before anything changes", "Send a message while the agent works") rather
than by the name of the feature that does it. Every topic says in two or three sentences what it
is for, then how to do it, and most have a button that takes you there.

It is for someone who has just installed the app, and just as much for someone who has used it for
weeks and never opened the user menu.

## Where

- **Guide** in the user menu at the foot of the session rail.
- **Open the guide** in the command palette (Ctrl+K). Typing "help", "rehber" or "how to" finds it
  too.
- **New here? Open the guide** on the welcome screen of a new chat.

The page belongs to no project, so it opens before any folder is open, and a window left on it
comes back on it after a restart.

## What is on it

Three sections:

- **Your first ten minutes**: four numbered steps, read in order. Connect a model, open a folder
  and write the first message, what the message box can do, and how much the agent may do without
  asking. The last one matters on day one: a new chat starts in **Bypass permissions**, where the
  agent edits files and runs commands without asking, and the step says how to change that.
- **Everyday work**: asking for a plan first, looking at and undoing what the agent changed,
  writing while it works, the terminal, files, Git and preview panels, the command palette,
  skills and `/` commands, memory, and what to do when a chat gets long.
- **When you want more**: subagents, teams, goals, scheduled tasks, Jira issues and pull requests,
  the web, MCP servers, hooks and plugins, another device, voice control, dictation, and updates.

A search box is above the sections. While you type, all the topics that match stand in one list,
the best first. It searches the way Settings does: type it in your own words, in English or Turkish
whichever the app is in, with any endings, and leave out accents if you like. When no topic has all
your words, the nearest ones are listed, and a line says so.

## The buttons

A topic's button does one of these, and nothing else:

- opens the settings page the topic is about;
- opens the setup of the built-in agent in a dialog (**Connect a model**; while new chats start on another agent, it
  opens Settings › Agents & models instead, see [First-run setup](../111-first_run_setup/en.md));
- opens the Subagents, Skills or Teams tab, the **Jira & PRs** page or the **Scheduled tasks** page;
- opens the command palette;
- puts an example message into the message box of a new chat. **It is never sent**: you read it,
  change it and send it yourself. It works with any agent. With no folder open, the new chat is a
  chat without a project.

Some topics have no button, because what they describe lives inside a chat (the panels, the
queue, restoring a message). Their text says where to click.

## The keys it names are yours

Where a text names a key (the command palette, a new chat, the terminal, changing the mode), it
shows the key as it is bound on your computer. If you changed a shortcut in Settings › Keyboard
shortcuts, the guide says the new one.

## It comes with the app

The texts are part of the app, not a web page: the guide works offline, and an update brings the
guide for that version. It is written in the app's two languages, English and Turkish.

The guide stores nothing. It does not record which topics you opened, and it sends nothing
anywhere.

## Not in this version

- No pictures or screenshots: the look of the app changes too often for them to stay true, so a
  topic names the button and where it is instead.
- It does not mark what you have already tried. (The welcome screen's
  [getting-started list](../168-getting_started_list/en.md) does that for the first five steps.)

## After an update

When the version you run was installed by the app's own update, a **What's new in 0.40.0** button
appears beside the search box and shows that version's release notes again. See
[What's new after an update](../167-whats_new_after_an_update/en.md).
