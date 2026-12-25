# Token usage of the built-in agent

Settings › Usage has a **Token usage** panel (it was on Agents & models, with the built-in agent chosen, until [Settings by subject](../138-settings_by_subject/en.md)). It opens with the numbers of the project you have open, read from the chat journals on this computer. Choose **All projects** to add up every project; without a project open, **Read all projects** does the same.

It shows:

- The total number of requests and tokens.
- Tokens per day, in your own time zone.
- Tokens per chat, largest first. A chat another chat started is marked as a child.

Each row has input, cached and output tokens, and the cache share: how much of the input came from the provider's prompt cache.

## What to keep in mind

- **Only the open project is read by itself.** Every project's journals together can be large, so they are read only when you choose **All projects**. Journals are only read, never changed.
- **Tokens only.** A provider profile has no prices, so the panel shows no cost.
- **"Not reported" is not 0%.** It means the provider's responses said nothing about the cache.
- **A branched chat is counted once.** What a branch copied from its source is not counted again.
- **The scan has limits:** 16 GiB of journals and 30 seconds, 500 chats and 366 days. The panel says when it stopped early or left rows out.
- Claude Code and other external agents keep their own records, so they are not part of this panel.
