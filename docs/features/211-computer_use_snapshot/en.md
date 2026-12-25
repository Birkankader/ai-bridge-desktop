# Computer use reads the screen as numbered controls, opens apps and waits

On Windows, computer use used to work mostly from screenshots: the agent looked at the picture, guessed the pixel to click, and looked again to see what happened. Now it can read the whole screen as text, with every control numbered, and act on a number instead of a pixel. It can also open an app by name, bring a window to the front, wait for something to appear, and use every display. It stops when you take the mouse or keyboard.

This works with every agent that uses the app's computer use (the built-in agent, Claude Code and the ACP agents), under the same [approval cards and Full control of the computer](../078-built_in_agent_computer_use_and_recovery/en.md). Linux and macOS do not have these tools yet.

## The snapshot

`snapshot` lists what is on the screen, read through Windows UI Automation:

- the window in front first, then the other windows that show, front to back, then the taskbar
- under each window, every control the mouse or keyboard can use, with a number in brackets: its type, name, value, its state (focused, disabled, on or off, selected, expanded, how far it is scrolled) and where its middle is in screenshot pixels
- text on the screen, without a number
- which windows are behind others, minimized or not responding, so the agent knows to bring one forward

For example:

```
Window "Untitled - Notepad" (Notepad) in front at 160,100 960x600:
[1] Edit "Text editor" = "hello" (focused) at 640,407
[2] MenuItem "File" (collapsed) at 180,127
Taskbar:
[3] Button "Start" at 16,780
```

A control under another window is left out, and a window wholly under another is only named. The text of a password field is never listed. AI Bridge's own windows are left out too, unless the agent asks for one by name, because they hold the chat the agent is working in.

Browsers and apps built on Chromium (Chrome, Edge, Brave, VS Code, Teams and many others) fill in their page for a reader only after it first asks. So when the first snapshot of such a window finds its page empty, it waits a moment and reads the window again.

The snapshot has limits: 300 entries by default (up to 1,000 on request), and about 6 seconds of reading. The window in front gets the larger share. When the list is cut, it says so. Games and other windows drawn by the graphics card have no controls to list, so for those the agent still uses a screenshot.

## Acting on a number

The mouse and keyboard tools (`left_click`, `double_click`, `right_click`, `middle_click`, `triple_click`, `mouse_move`, `scroll`, `type` and `left_click_drag`) take `label: <number>` in place of coordinates. Before the mouse moves, the control is found again in its window:

- If the window moved since the snapshot, the mouse goes to where the control is now.
- If another window now covers the control, or the control is gone, nothing happens and the agent is told to take a new snapshot.

The numbers last until the next snapshot. `run_control_sequence` also accepts a snapshot's id, with the numbers of the window in front as its targets.

## Typing into a field

`type` now also takes:

- **`label`**: click that field first.
- **`clear`**: empty the field first, with Ctrl+A and then Backspace.
- **`press_enter`**: press Enter after the text.

When it typed into a numbered field and did not press Enter, it reads the field back and says what it now holds, so the agent sees a value the field refused or changed. A password field is never read back.

## Opening apps and switching windows

- **`open_app`** opens an app by the name the Start menu shows, for example "Calculator", "Excel" or "Visual Studio Code", the same way the Start menu opens it. It waits up to 10 seconds for the app's window. When several apps match equally, it names them and opens none.
- **`switch_window`** brings a window to the front by a part of its title or by its process id, and restores it if it was minimized. It can also move or resize the window.

## Waiting for something

`wait_for` waits until something is true, so the agent does not have to take screenshot after screenshot:

- **`text_appears`** or **`text_disappears`**: some text appears in, or disappears from, the window in front (or a window the agent names).
- **`window_in_front`**: a window whose title contains some text comes to the front.

It answers as soon as the condition holds, or says that it timed out after 0.5 to 60 seconds (10 by default).

## A screenshot with the numbers on it

`snapshot` with `screenshot: true` also returns a screenshot with a coloured box around each numbered control and its number at the box's corner. The agent sees the picture and the list together and can tell which number is which control. A model that does not read images gets only the list.

When the snapshot names a window, the picture shows that window alone, as it draws itself, even where other windows cover it. If the window will not draw itself (it is minimized or not responding, for example), the picture is the display, and the agent is told why. An older app that does not know about display scaling (many WinForms and Win32 tools) is pictured at full size on a scaled display too, with the numbers on its controls. Before 0.86.1 it showed at half size in a corner, with the numbers beside its controls.

## Every display

`screenshot` takes `display` (1 is the primary display). The other tools then take that display's pixels, until the agent captures another display. The snapshot lists controls on every display and names the display of a control that is not on the one captured. Displays with different scaling now give exact positions.

## Working in a window behind yours

The agent can work in a window while you keep the mouse and keyboard, even when that window lies behind others. It takes a snapshot of that window by name and then uses these tools on its numbers. None of them moves the mouse, presses a key or brings the window to the front:

- **`press_control`** presses a button, ticks or clears a check box, picks a list item or radio button, or opens or closes a tree node. For a check box it says whether it is now on or off.
- **`set_control_text`** puts text into a field. When the field already holds text, it writes over it only when told to replace it or add to it, so nothing you wrote there is lost by mistake. It then reads the field back and says what it holds now, and what it held before. It never writes into a password field.
- **`scroll_control`** scrolls a list, a document or a page, and says how far down or across it is now, or that it was already at the end.
- **`window_menu`** lists a classic menu bar (File, Edit, View…) with each command's shortcut and whether it is ticked or disabled, and chooses a command, for example File › Save As, without opening the menu on the screen.

What would open over your work, such as a drop-down list or a menu that is not a classic menu bar, is left to the mouse tools. So is a control that offers none of these actions. When one of these tools refuses, it says why and which mouse tool to use with the same number.

Because these tools do not touch the mouse or keyboard, they do not wait for you to stop using them.

## When you take the mouse or keyboard

Before a tool moves the mouse, presses a key or changes which window is in front, it checks when you last used the mouse or keyboard. If that was less than 0.7 seconds ago, the tool waits until you stop. If you keep going for 10 seconds, it does nothing and tells the agent that you are using the computer. The agent then waits or asks you in the chat. Your input and the agent's never mix. Input the agent itself just sent does not count as yours.

## While the screen is locked

The agent can go on working in your windows while the screen is locked (Win+L, or the lock after the computer went unused), also once the display has turned off. Behind the lock screen your windows keep running, answer Windows accessibility and draw themselves, so these still work:

- `snapshot` with a window's name lists its controls, and with `screenshot` it pictures that window alone;
- `window_layout`;
- `press_control`, `set_control_text`, `scroll_control` and `window_menu`.

The mouse, the keyboard and pictures of the screen itself reach nothing while the screen is locked. So `screenshot`, `cursor_position`, the mouse and keyboard tools, `open_app` and `switch_window` now refuse at once and do nothing. They tell the agent that the screen is locked and which tools still work. Before, they failed after a few seconds with the system's words for some other error, such as "The operation completed successfully." A snapshot says that the screen is locked too, and gives no picture of the screen, only of a window it names.

When those tools cannot do the job, the agent asks you to unlock the screen. **Keep the screen on and unlocked**, in Settings › Computer & remote access, keeps the screen from locking on its own while an agent works ([103](../103-working_without_interruption/en.md)).

This was measured on Windows 11 with a WinForms window, 15 and 90 seconds after the lock: a press, a text, a scroll and a menu command all landed, and the window's picture showed what had changed while the screen was locked. A browser window (Edge) stops drawing behind the lock: its picture is the last one it drew before the lock, and the snapshot says so. Its controls were not tried.

The same holds for a browser or an Electron app (Slack, Teams, VS Code) that another window covers completely, with the screen unlocked: it draws nothing new until part of it shows again, so the picture of that window alone may be older than it looks. Its controls are read anew each time.

## What is not here

These tools follow what [Windows-MCP](https://github.com/CursorTouch/Windows-MCP) does well. AI Bridge does not take its PowerShell, file, registry and process tools, because the agent already has its own tools for those, behind their own approvals. Nothing about your screen or your use of these tools leaves the computer, except what the agent sends its model.
