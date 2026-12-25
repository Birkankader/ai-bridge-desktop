# Voice control, and a faster Computer Use

You can now talk to AI Bridge and it uses your Windows computer for you: it opens apps, clicks, types, finds
things on the screen, explains what is in front of you, and hands long work to a chat. The same work made
[Computer Use](../078-built_in_agent_computer_use_and_recovery/en.md) faster for every agent.

## Start

Click **Voice control** in the side bar, or press **Ctrl+Alt+J** in any program. A small bar opens at the top of
the screen and listens. It never takes the keyboard from the program you are in.

- **Tap** the shortcut to open or close the bar. **Hold** it to talk only while you hold it.
- Click the round button to turn the microphone off and on, or the pencil to write instead.
- Speech is read on this computer. The app downloads the two speech models it needs, **Turkish** and **Balanced**, by
  itself a little after it starts (about 260 MB, one time), from where its updates come from, and the bar shows how far
  it is. In Settings you can have a provider's speech-to-text model read it instead. It only writes down what you say: what the built-in commands do not know is worked out by
  the model of your provider profile, the one your chats use, unless you choose another in Settings.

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
| "copy the card", "close the card" (or "the summary") | the card with a longer answer, see below |
| "check voice control" | tries the screen, the microphone, the speech model and the model, and says what is wrong |
| "wait 5 seconds" | lets that much time pass, for the next command or in a routine |
| "stop", "wait", "go on", "yes", "no", "again", "then open the calendar" | steers what is running |

Everything else goes to your model with a picture of the window in front: "what does this error mean?", "reply
that I will be ten minutes late", "make this table bold". It draws on the screen when it shows you something; rest the
mouse on a drawing and an X takes it away, or say "clear the drawings". You
can go on talking while it works, to correct it or to add the next thing. A second pointer, an arrow in the colour of
the drawings, glides to where it clicks and goes away once it is done.

### A summary opens on a card

Say "summarize this page", "what does this mail want from me?" or "compare these two plans", and the answer is
written on a **card** at the side of the screen, while the bar says one short sentence. The same goes for a list, steps
to follow, a translation and any other answer that is too long to listen to.

- For a page, a mail or a document it reads **the whole text first**, not only the part you see (up to about 40,000
  characters; it tells you when there was more). A program that gives its text to nobody, such as a game or a scanned
  picture, is summarized from what is on the screen.
- The card fills while the model writes it. It is as high as its text, up to most of the screen; the rest scrolls.
- Go on talking about it: "make it shorter", "in English", "add the dates". A new card takes the place of the last one.
- **Copy** puts it on the clipboard as plain text, **X** closes it, and dragging its head moves it; the next card opens
  where you left it. Closing the bar closes the card.
- It lies over your programs without being in the way: it never takes the keyboard, is not in screenshots, and when the
  app clicks something under it, the click goes through.
- Links and pictures are left out, because a text on your screen could have put them there.

A short pause does not cut a text in two. In Turkish the word that asks for typing comes last ("Merhaba, adım Sam …
nasılsınız yaz"), so what you said just before the pause is typed with the rest.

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

## A model that hears you itself

Name a **Live model** in **Settings › Voice control › Advanced** and your voice goes straight to it. It hears how you say
it and sees the window and your mouse pointer while you are still speaking. With **Say the answers aloud** on it
answers in its own voice; begin to speak and it is silent.

It works without a speech model too. But then the live model is the only one that hears you: "stop" takes as long as it
needs to hear it (Esc twice, the mouse or three claps still stop at once), and a question needs a click instead of a
spoken yes. With the speech model of this computer or your provider's, everyday commands, "stop" and "yes" are read at
once as before, and only the rest waits for the live model.

- It is off until you name a model, for example `gpt-realtime`, and your provider must offer a live connection: OpenAI's
  Realtime API or a gateway that has the same (`/v1/realtime`), Gemini Live, or Qwen Omni. It may be another provider
  profile than the one for the normal model.
- **Check** in the unfolded bar tries whether it answers. When it does not, the bar says so, and the normal model goes on
  if your words were read on this computer or by a speech-to-text model.
- The rules are the same: it asks before what cannot be taken back, your mouse stops it, and the limits count it too.
  Live models often cost more for sound than for text, and the prices you type are one for both.

## The language you speak

It listens for Turkish. An update that brings this sets it for everyone, with speech read on this computer by the
**Turkish** model, whatever was chosen before; what you choose after that stays. To speak another language, pick it under
**Language you speak to voice control** in Settings.

**The computer's or the app's language** there listens for the language of your computer's region, of the app and of your
keyboard, so you can speak two of them. A few words are easily taken for English and then written by their sound
("not after natch" for "Not defterini aç"), so they count as English only when the speech model is very sure. A
provider's speech model does not say how sure it is: anything shorter than four seconds is read in your own language
there, unless your provider profile names a language. Pick one language if it mixes them up.

The speech model on this computer is told in Turkish and English what everyday commands sound like, because a few short
words alone are easily heard wrong, and the names of the programs you have, so "Outlook" is not taken for a word of your
language. The names stay on your computer. While you dictate it is told neither. For Turkish there is a [model of its
own](../229-turkish_speech_model/en.md), smaller, faster and better at it. Of the others, **Best** hears best but reads several times as long as **Balanced**: on a fast computer with no use of its
graphics card about two seconds for a command such as "open Notepad" and four for a longer sentence, against half a
second and just under one.

## Teach it

- "Learn: open the report", then do it yourself and say "done". From then on "open the report" repeats it. When a
  button has moved, the model takes over from there.
- Or write one in Settings, under **Routines, remembered things and history**: a name and what you would say, one
  command on each line. A command with a blank, such as "type {text}", takes the words you say after the name.
- "Remember that my browser is Edge", "forget Edge". "In this app remember that dates go day first" is kept for the
  program in front, and the model is told it only while that program is in front.
- With a site open in your browser, say "call this page Jenkins". From then on "go to Jenkins" and "open Jenkins" open
  that address. Or say the address: "the address of Jenkins is ci.example.com". "Forget Jenkins" takes it back, and
  naming another page Jenkins moves the name there. In Turkish: "buraya Jenkins de", "Jenkins'e git", "Jenkins'i unut".

"Go to Bitbucket" and "open Jira" need no teaching: they open the servers you connected in Settings › Jira, Bitbucket &
Office, not the public sites of the same name.

All of it is in **Settings › Voice control**, with the shortcut, the microphone, the language, the speech model, the
model that thinks, answers said aloud, and the history of what you asked for. The rest waits in its **Advanced** box: a
wake word, how it stops and goes on, the look and place of the bar, the size and colour of the drawings, your own
instructions, the live model and the two limits.

- **Token limit** ends what the model may use for one opening of the bar. The page also says how many were used so far.
  The built-in commands use none and go on. When your server does not say how much a request used, the app estimates it.
- **Limit in money**: type what your provider asks for a million tokens read and written, in its own currency, and a
  limit in that currency appears, with what was spent so far. The app does not know prices, so without yours there is
  no such limit. Tokens from your provider's cache count at the full price, so the sum is rather too high than too low.
  Speech sent to a provider's speech model is not counted. Whichever limit is reached first ends it; both are checked
  before a request, so one already on its way still finishes.
- **Start with Windows** (Settings › Computer & remote access, off at first) opens the app minimized when you sign in, so the
  shortcut always works. The microphone stays off until you open the bar.

## What goes where

With the model on this computer your voice never leaves it; no sound is kept. With a live model the sound of everything
you say while the microphone is on goes to its provider as you speak, and pictures of the window with it: built-in
commands too, and also when the wake word turns out to be missing. The app keeps none of it. What the built-in commands do not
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
pictures feels best; choose one for voice control alone under **Settings › Voice control › Model for voice commands**.
