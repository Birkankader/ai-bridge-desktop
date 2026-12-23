# Voice control, and a faster Computer Use

You can now talk to AI Bridge and it uses your Windows computer for you: it opens apps, clicks, types, finds
things on the screen, explains what is in front of you, and hands long work to a chat. The same work made
[Computer Use](../078-built_in_agent_computer_use_and_recovery/en.md) faster for every agent.

## Start

Click **Voice control** in the side bar, or press **Ctrl+Alt+J** in any program. A small bar opens at the top of
the screen and listens. It never takes the keyboard from the program you are in.

- **Tap** the shortcut to open or close the bar. **Hold** it to talk only while you hold it.
- Click the round button to turn the microphone off and on, or the pencil to write instead.
- To understand speech on this computer the app needs a speech model (190 MB, one time). The bar offers the
  download. If your provider profile has a speech-to-text model, that one is used instead.

## What you can say

In English or Turkish these run at once, with no model and nothing sent anywhere:

| You say | It does |
|---|---|
| "open Notepad and type hello", "go to example.com" | opens apps and pages, types |
| "click Save", "double-click Report", "right-click that" | clicks by name; "that" is what you point at |
| "show numbers", then "seven" | numbers every control and clicks the one you say |
| "type see you at ten into the subject field", "clear the subject field", "set the width to 40" | writes into a field by its name |
| "turn on dark mode", "uncheck the newsletter box" | switches a box, and leaves one alone that is set so already |
| "choose Print from the File menu", "choose Dark from the Theme list" | opens the menu or list and clicks the entry |
| "drag report to archive" | drags one thing onto another, by their names |
| "scroll until References is visible", "wait until Saved appears" | goes on until the words are on the screen |
| "scroll down", "go back", "copy", "save", "press ctrl enter", "go to tab 3", "select the line", "make it bold" | keys, scrolling and the like |
| "maximize", "switch to Edge", "close the window", "show the desktop" | windows |
| "start dictation" … "stop dictation" | types everything you say |
| "take a screenshot", "record the screen for 10 seconds" | the clipboard, or a video in your Videos folder |
| "tell me when the build is done", "stop watching" | looks at the window every few seconds and tells you, while you work on |
| "look at screen 2", "follow the window" | looks at that screen from now on, or again at the one your window is on |
| "use only this window", "use all windows" | keeps to one window and refuses every step that would leave it |
| "open github in a separate browser" | a browser with an empty profile: none of your sign-ins, history or cookies |
| "copy the answer", "type the answer" | what it just told you, on the clipboard or where the cursor is |
| "check voice control" | tries the screen, the microphone, the speech model and the model, and says what is wrong |
| "wait 5 seconds" | lets that much time pass, for the next command or in a routine |
| "stop", "wait", "go on", "yes", "no", "again", "then open the calendar" | steers what is running |

Everything else goes to your model with a picture of the window in front: "what does this error mean?", "reply
that I will be ten minutes late", "make this table bold". It draws on the screen when it shows you something; rest the
mouse on a drawing and an X takes it away, or say "clear the drawings". You
can go on talking while it works, to correct it or to add the next thing.

"Write a long report about …" starts a chat of its own in the app, so your computer stays free.

## You stay in charge

- **Your own mouse and keyboard always win.** Move the mouse and it waits, looks again and goes on when you are
  done. **Esc twice**, "stop", the stop button or **three claps** ends everything at once. How soon the mouse
  stops it is a setting, for a desk that shakes.
- It **asks before** it sends, installs, agrees to something, signs out or runs a command: say "yes" or click.
  A button you name yourself ("click Send") is not asked about again, unless you chose **Ask first**.
  **Deleting and paying take a click**, not a spoken yes. It never types into a password field.
- Four ways to work, in the bar's menu: **Do it**, **Ask first** (every step), **Show me** (it points, you click)
  and **Only tell** (it touches nothing).
- The bar is not in screenshots. The computer is only used while the bar is open, and only from this computer,
  never from a paired device.

## The language you speak

It listens for the language of your computer's region and the language of the app, so you can speak Turkish while the
app is in English. Pick one language in Settings if it mixes them up.

## Teach it

- "Learn: open the report", then do it yourself and say "done". From then on "open the report" repeats it. When a
  button has moved, the model takes over from there.
- Or write one in Settings: a name and what you would say, one command on each line. A command with a blank,
  such as "type {text}", takes the words you say after the name.
- "Remember that my browser is Edge", "forget Edge". "In this app remember that dates go day first" is kept for the
  program in front, and the model is told it only while that program is in front.

All of it is in **Settings › Voice control**, with the shortcut, the microphone, the language, the speech model, the
model that thinks, a wake word, answers said aloud, the look and place of the bar, the size and colour of the
drawings, and the history of what you asked for.

- **Limit while it is open** ends what the model may use, in tokens, for one opening of the bar. The page also says
  how many were used so far. The built-in commands use none and go on. When your server does not say how much a
  request used, the app estimates it.
- **Start with Windows** (Settings › Devices & system, off at first) opens the app minimized when you sign in, so the
  shortcut always works. The microphone stays off until you open the bar.

## What goes where

With the model on this computer your voice never leaves it; no sound is kept. What the built-in commands do not
know goes to the model of your provider profile, with a picture of the window in front and the names of its
controls. Password fields are black in that picture, and what you type into one is not learned. While it looks out for something, such a picture goes to the model each time the window changed, for two
hours at most. The history of commands is a file on your computer that you can empty.

## Computer Use is faster too

The agents' Computer Use got the same engine: several steps in one call with a check after them, smaller pictures,
no fixed waits (it goes on when the screen is still), typing without pauses, a closer look at part of the screen,
drawings on the screen to point something out, a screenshot to the clipboard and a short recording.

How it compares with ChatGPT's Skydive and the open source tools it learned from is in [comparison.md](./comparison.md).

## Limits

Windows only. A separate browser stays open when the bar closes; its profile is a temporary folder that is removed
the next time one opens. A program that runs as administrator does not take input from AI Bridge. A quick model that reads
pictures feels best; choose one for voice control alone under **Settings › Voice control › Model**.
