# The built-in agent can use your computer, and goes on after a provider error

Two things that worked with Claude Code now work with the built-in AI Bridge agent as well.

## Computer use

Turn on **Computer use (experimental)** in Settings › Behaviour & permissions, on the **All projects** tab. A built-in chat can then take screenshots and use the mouse and keyboard.

- **You approve each call.** The card shows the exact action. "Allow this tool for this chat" lets that one tool run without a card until the chat ends, so you can allow screenshots and still approve every click.
- **Only the global setting counts.** A repository cannot turn this on for the built-in agent, so on the **This project** tab the switch is disabled. Claude Code and the ACP agents keep reading the project value as before.
- **Screenshots stay in the chat's own folder** and show on the tool's card when you open it. The model is sent the newest three; older ones are replaced by a note telling it to take a new one.
- **A window that is not responding holds nothing up.** `window_layout` asks only the window it reads. If that window is not responding it says so and the agent can use a screenshot instead; if reading a window takes more than about 12 seconds, the call ends with that message.
- **Plan mode and child chats** do not get these tools.
- **A model that does not read images** gets a text description of the screen, as with Claude Code. That is the case when "The model accepts images" is off for the provider, or the model is listed in `textOnlyModels`.

Keep in mind: these actions run as you, with no sandbox, and restoring a checkpoint cannot undo them. Two chats running at the same time share one mouse. Turning the setting off stops a running chat from using it.

## Going on after an error

When a provider fails after its own retries, or a reply breaks off in the middle, the chat no longer stops there. A line above the input says what happened and counts down, then the same request goes out again:

| What failed | Attempts | Wait |
|------|------|------|
| The connection | 8 | 2 s, growing to 30 s |
| The provider (overloaded, 5xx) | 6 | 5 s, growing to 60 s |
| A rate limit | 4 | 60 s, or longer if the provider asks for that |

A reply that broke off is answered again from the start, and its partial text disappears, since nothing it said was used. No tool runs twice: a tool only runs from a complete reply. **Stop** ends the wait. If the attempts run out, the chat says so and offers **Continue where it left off**; your conversation is kept.

A reply cut off by the model's output limit now also goes on by itself, up to three times, asked to work in smaller steps. It shows as a "Resumed where the reply was interrupted" line. Compacting a full conversation already worked and has not changed; a summary that hits a temporary failure is now tried again as well.

A chat with a [goal](../077-goal/en.md) keeps waiting out an outage the way it did.

The technical record is in [the native runtime document](../../desktop/NATIVE_RUNTIME.md#automatic-recovery-of-a-native-turn--2026-11-02).
