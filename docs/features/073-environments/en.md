# Environments: every folder in the sidebar, and one environment over several folders

The left sidebar used to show one project at a time, under a project switcher, with date headings between the chats and a short list of "Other projects" below. Working in two projects meant going back and forth through that switcher, and a folder you had just opened did not show up anywhere until it had a Claude Code chat.

The sidebar is now the list of your **environments**: the folders you work in, one under another, each with its own chats.

## What you see

From the top: **New chat** (in the environment this window is in), the search, and **Environments**.

Each environment is one quiet row with its name and a chevron. A click opens or closes it, and what you left open stays open next time. Under an open environment its chats are listed newest first, on one line each. When a chat was last touched is in its tooltip. The first eight are shown, then **Show more**. The list of environments shows the twelve you used last and the one you are in, then **Show all**.

Hovering an environment shows a **+**, which starts a new chat there, and a **⋯** menu (a right click opens it too).

## Prompts in different projects

Click a chat under any environment, or the **+** of any environment, and this window moves there. Whatever the chat you left was doing goes on. You can give a prompt in one environment, go to another and give one there, and come back.

The chat on your screen always has its row. Closing the environment it is in leaves that one row showing, and a chat older than the part of the list that has loaded is fetched until it is there.

A chat at work says so at the end of its row (**Running**, **Waiting for you**). A closed environment shows a dot on its row while one of its chats is at work, so nothing has to stay open to be watched.

Ctrl+click or a middle click on a chat still opens it in a window of its own.

## The name

**⋯ › Rename** changes the name in place: Enter saves, Escape leaves it. This is a display name. The folder on the disk keeps its name, and clearing the name of a single-folder environment brings back the folder's name.

## One environment over several folders

**⋯ › Add a folder…** lets one environment look at another folder too, for projects that are separate but belong together. The agent works in the first folder, as before, and can read and change the others: the built-in agent has them as workspace roots, and Claude Code gets them as `--add-dir`.

Nothing is lost by adding one: the environment keeps its name and its chats, and if this window is in it, it stays on the chat it has open. A Claude Code chat that is already running picks up the new folder when it next starts its process. An environment with several folders names them under its heading while it is open, and **⋯ › Manage folders…** removes folders or changes the name.

To make one from nothing, use **+ › New environment with several folders…** at the head of the list.

A linked folder that is missing (an unplugged drive, say) is left out of the turn rather than stopping it.

Subagents of the built-in agent work here too. Each one works in a copy of one folder: the first folder unless the agent names another, and only that folder. Work across two folders is one subagent per folder, and each result comes back to the folder it was copied from, after the usual card. Each folder a subagent works in has to be the top of its own Git repository, as for any subagent.

## Adding and removing

**+ › Open a folder…** puts a folder on the list and starts a chat in it. Folders are on the list if you opened them, if they have Claude Code chats, or if they only have built-in agent chats.

A folder you gave a second folder takes the place of that folder on the list. Opening it again with **+ › Open a folder…** opens it on its own instead of taking you back into the environment with both: the folder gets its own row again, with the chats from before the second folder that you have not sent in the environment since, and the environment keeps its name, both folders and the chats you sent in it.

**⋯ › Remove from list** takes an environment off the list after asking. No folder and no chat is deleted. A folder comes back when you open it again; a chat of a removed multi-folder environment goes back under its first folder.

## Good to know

- **Include chats from subfolders** in the menu is the same setting as before and applies to every single-folder environment.
- The search filters the chats of the environment you are in by title and looks inside its conversations, as before. In other environments it matches their names and folders, and the titles of the chats already loaded under an open one. It is not yet a search across every chat of every environment.
- Another window's list catches up with a folder you added or renamed when that window reloads its list. What the chats are doing is live in every window.
- The project selector and a few older texts still say "workspace" for an environment with several folders.
