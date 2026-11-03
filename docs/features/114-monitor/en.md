# Monitor

Settings › Agents & models › Monitor (with the built-in agent chosen) shows what the built-in agent is doing, and refreshes every three seconds while it is on screen.

- **Chats.** The running ones and the latest eight, with their state, turns, provider retries and waits (until when, for a wait in progress), goal, cache share and the size of the journal. A provider that says nothing about its cache reads "not reported", not 0%.
- **The queue.** How many chats hold a slot, how many slots there are and how many wait.
- **Last errors.** The latest error of each listed chat, newest first, in the words the chat recorded, cut to 500 characters.
- **MCP servers.** Name, state, how many tools it offers, and its error. Never its configuration, which can hold secrets.
- **Background processes.** What this app run started: command, running or exit code, bytes of output.

It changes nothing and collects nothing. The live part is what the app already holds and the rest is read from the chats' journals; nothing is written and nothing leaves the machine. A journal is read once: a refresh reads only what was appended. While a very large one is read for the first time the page says "Reading journals…" and its numbers grow to their true value.
