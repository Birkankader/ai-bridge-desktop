# The built-in agent can use your computer, and goes on after a provider error

Two things that worked with Claude Code now work with the built-in AI Bridge agent as well.

## Computer use

**Computer use (experimental)** in Settings › Computer & remote access, on the **All projects** tab, is on by default since [New defaults](../127-new_defaults/en.md). A built-in chat can then take screenshots and use the mouse and keyboard.

- **You approve each call, unless you hand the computer over.** The card shows the exact action. "Allow this tool for this chat" lets that one tool run without a card until the chat ends, so you can allow screenshots and still approve every click. **Full control of the computer**, the row under it and also on by default, takes the cards away for every chat of the built-in agent: each action runs at once and is still recorded in the chat. Turning it off holds from the next action. A [hook](../072-hooks/en.md) that answers `ask` still brings its card. It counts for the built-in agent only: on Claude Code and the ACP agents their own permission mode decides.
- **A frame shows that the agent has the computer.** On Windows, from an agent's first computer use step, a thick frame in the logo's graphite, with a thin ivory line along its inside, rounded inner corners and a soft shadow, blinks around every screen: it goes out completely and comes back about once a second. It goes out when the turn ends, or 30 seconds after the last step, as with an approval card you leave open or a slow model; the next step brings it back. Clicks go through it, it never takes the focus, and screenshots, screen recordings and screen sharing do not show it. This holds for every agent that uses the app's computer use. Linux and macOS do not draw it yet.
- **Several steps in one reply.** Clicks, keys and typing are instant and a screenshot takes about 150 ms, so the time goes to approval cards and to the model's replies. The agent is now told to send steps it can already tell from the screen together, for example a click, the text to type and a screenshot last. A screenshot taken within 250 ms of an input waits out the rest of that time, so it shows the result.
- **Windows forms can be operated by control.** `snapshot` lists every window on the screen with its controls numbered, and the mouse and keyboard tools take a number in place of coordinates; it also opens apps, switches windows, waits for text and uses every display: see [Computer use reads the screen as numbered controls, opens apps and waits](../211-computer_use_snapshot/en.md). `list_controls` reads the foreground window and returns a compact list of named controls, each with a target number. `run_control_sequence` accepts one to eight steps from that snapshot. It can activate a button, replace or check a field's exact value, and wait briefly for an observed control to become enabled. The usual approval covers the listed steps in order. A fresh list invalidates the old targets. At each step the helper checks the foreground window and resolves the control again. A failure reports the step and how many earlier steps finished. Those changes remain in the application. For a custom-drawn interface the screenshot and coordinate tools are still available.
- **You can keep typing while the agent tests a Windows app.** Ask it to start a separate test instance, fill a field, press Save and verify the result. The test window opens on a separate Windows desktop and stays out of your way. The agent launches the executable through its usual command tool with the arguments from `prepare_app_test`. During the test its computer-use tools can operate only controls in the test processes. A custom-drawn button needs to expose a Windows accessibility action for the agent to press it. The launcher creates a temporary profile per launch for standard Windows installations of Chrome, Edge, Chromium and VS Code. Browser downloads go into that profile. Portable VS Code and browser policies that redirect profile data can prevent isolation. For a project executable, the agent can use a directory option after verifying in its startup code that the option separates both stored data and the single-instance lock. A self-contained multi-instance test fixture can run with its own test data. When no suitable mechanism is known, the launcher refuses the test. `finish_app_test` closes the test processes and deletes the test profiles.
- **Timing is available in the built-in chat's raw records**, in its ⋮ menu under **Raw records (JSON)**. While computer use is enabled, a `computer_use_timing` event records each model request's total time and time to the first provider frame in milliseconds. Its request ID joins it to the request and retry records. A computer-use tool result carries `mcp.beforeDispatchMs` (checks, approval and preparation) and `mcp.roundTripMs` (helper and transport). The timing summary shows successful and total calls by tool name and totals model requests and provider retries for the runs that used the computer. A sequence also returns the duration of each attempted step.
- **Only the global setting counts.** A repository cannot turn this on, or hand the computer over, for the built-in agent, so the **This project** tab does not show these switches while new chats start on it. Claude Code and the ACP agents keep reading the project value of `computerUse` as before.
- **Screenshots stay in the chat's own folder** and show on the tool's card when you open it. The model is sent the newest three to seven; older ones are replaced, five at a time so the [provider's cache](../083-prompt_caching/en.md) survives between those steps, by a note telling it to take a new one.
- **A window that is not responding holds nothing up.** `window_layout` asks only the window it reads. If that window is not responding it says so and the agent can use a screenshot instead; if reading a window takes more than about 12 seconds, the call ends with that message.
- **An Android emulator or phone is driven through adb**, not through its window on the desktop, when adb is on this computer: see [The agent tests Android apps on an emulator through adb](../206-test_android_apps/en.md).
- **Plan mode and child chats** do not get these tools.
- **A model that does not read images** gets a text description of the screen, as with Claude Code. That is the case when "The model accepts images" is off for the provider, or the model is listed in `textOnlyModels`.

Keep in mind: these actions run as you, with no sandbox, and restoring a checkpoint cannot undo them. Two chats running at the same time share one mouse. Turning the setting off stops a running chat from using it.

## Connect an open browser tab on Windows

1. Start the installed Windows app. It registers the bundled native messaging host for Chrome and Edge under your Windows account. It checks the paths again on launch, including after an update or a move.
2. Under **Settings › Tools & MCP servers › Browser bridge**, choose **Set up in Chrome** or **Set up in Edge**. AI Bridge copies the folder path and opens that browser’s extensions page. Turn on **Developer mode**, choose **Load unpacked**, and paste the path. If clipboard access is unavailable, the path is also selectable in Settings. This browser step is once per profile.
3. Open the page you want to use in your signed-in profile. Click the **AI Bridge** extension and **Connect this tab**. Paste the displayed tab code in your chat along with the task. Computer use must be enabled.
4. The agent lists the document's controls, then fills a field, selects an option, or clicks a button by its returned target. Form events run on the page in your existing browser session. The tools return labels and control types. Session cookies and existing field values stay in the browser.
5. Choose **Disconnect** in the extension to revoke the code. Reloading or navigating within the same origin keeps the code and requires a fresh control list. Changing origin or closing the tab revokes the code. Switching to another tab leaves the original tab connected.

Controls in embedded frames, password fields, file pickers and browser-internal pages are outside this bridge. The browser action may submit a form immediately. Actions use the computer-use approval settings of the chat that received the code.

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
