# Export and import a built-in chat

You can save a chat of the built-in agent as one file, and make a new chat out of such a file, on this computer or another. Both are in the top bar's ⋮ menu, under **Export and import**.

## Export

**Export as an AI Bridge file** asks where to save and writes one `.aibridge-chat.json` file with the conversation, its title and the images and text files you attached.

These stay behind: your provider keys, saved tool output, checkpoints, retained worktrees and child chats.

A chat is not exported while it is running. It is also not exported if it contains the API key of one of your provider profiles, for example because you pasted it or a tool read it. Nothing is cut out of a chat for you. Branch the chat from before that message and export the branch, or change the key at your provider so the old one no longer matches your profile. Images are not searched for keys.

## Import

**Import a chat from a file** asks for the file, then for the project folder it belongs to. The chat opens as a new chat there.

- An import never overwrites a chat. Importing a file twice makes two chats.
- A file that fails any check changes nothing.
- The chat uses your own model and your own rules from its next turn on. The rule files and system text it had on the other computer are not used.
- A goal that was being worked on arrives stopped.

## What to keep in mind

An exported file holds everything the chat said and read, including file contents and command output. Read it before you share it, because the key check only covers your provider keys.

An imported chat is someone else's conversation. The agent reads it as history, so treat a file from a stranger as you would any other text from a stranger.
