# The built-in agent can use your computer, and goes on after a provider error

Two things that worked with Claude Code now work with the built-in AI Bridge agent as well.

## Computer use

**Computer use (experimental)** in Settings › Behaviour & permissions, on the **All projects** tab, is on by default since [New defaults](../127-new_defaults/en.md). A built-in chat can then take screenshots and use the mouse and keyboard.

- **You approve each call, unless you hand the computer over.** The card shows the exact action. "Allow this tool for this chat" lets that one tool run without a card until the chat ends, so you can allow screenshots and still approve every click. **Full control of the computer**, the row under it and also on by default, takes the cards away for every chat of the built-in agent: each action runs at once and is still recorded in the chat. Turning it off holds from the next action. A [hook](../072-hooks/en.md) that answers `ask` still brings its card. On Claude Code and the ACP agents the row is disabled; their own permission mode decides.
- **A frame shows that the agent has the computer.** On Windows, from an agent's first computer use step, a thick frame in the logo's graphite, with a thin ivory line along its inside, rounded inner corners and a soft shadow, blinks around every screen: it goes out completely and comes back about once a second. It goes out when the turn ends, or 30 seconds after the last step, as with an approval card you leave open or a slow model; the next step brings it back. Clicks go through it, it never takes the focus, and screenshots, screen recordings and screen sharing do not show it. This holds for every agent that uses the app's computer use. Linux and macOS do not draw it yet.
- **Several steps in one reply.** Clicks, keys and typing are instant and a screenshot takes about 150 ms, so the time goes to approval cards and to the model's replies. The agent is now told to send steps it can already tell from the screen together, for example a click, the text to type and a screenshot last. A screenshot taken within 250 ms of an input waits out the rest of that time, so it shows the result.
- **Only the global setting counts.** A repository cannot turn this on, or hand the computer over, for the built-in agent, so on the **This project** tab both switches are disabled. Claude Code and the ACP agents keep reading the project value of `computerUse` as before.
- **Screenshots stay in the chat's own folder** and show on the tool's card when you open it. The model is sent the newest three to seven; older ones are replaced, five at a time so the [provider's cache](../083-prompt_caching/en.md) survives between those steps, by a note telling it to take a new one.
- **A window that is not responding holds nothing up.** `window_layout` asks only the window it reads. If that window is not responding it says so and the agent can use a screenshot instead; if reading a window takes more than about 12 seconds, the call ends with that message.
- **Plan mode and child chats** do not get these tools.
- **A model that does not read images** gets a text description of the screen, as with Claude Code. That is the case when "The model accepts images" is off for the provider, or the model is listed in `textOnlyModels`.

Keep in mind: these actions run as you, with no sandbox, and restoring a checkpoint cannot undo them. Two chats running at the same time share one mouse. Turning the setting off stops a running chat from using it.

## Going on after an error

When a provider fails after its own retries, or a reply breaks off in the middle, the chat no longer stops there. A line above the input says what happened and counts down, then the same request goes out again:

| What failed | Wait |
|------|------|
| The connection | 2 s, growing to 30 s |
| The provider (overloaded, 5xx) | 5 s, growing to 60 s |
| A rate limit | 60 s, or longer if the provider asks for that |

A reply that broke off is answered again from the start, and its partial text disappears, since nothing it said was used. No tool runs twice: a tool only runs from a complete reply. **Stop** ends the wait. There is no limit on the attempts: see [A built-in chat runs until you stop it](../082-a_turn_runs_until_you_stop_it/en.md).

A reply cut off by the model's output limit now also goes on by itself, asked to work in smaller steps. It shows as a "Resumed where the reply was interrupted" line. Compacting a full conversation already worked and has not changed; a summary that hits a temporary failure is now tried again as well.

A chat with a [goal](../077-goal/en.md) keeps waiting out an outage the way it did.

The technical record is in [the native runtime document](../../desktop/NATIVE_RUNTIME.md#automatic-recovery-of-a-native-turn--2026-11-02).
