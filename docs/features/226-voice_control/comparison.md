# Voice control beside Skydive and four open source tools

Read on 2026-12-23: OpenAI's own pages and press reports on Skydive, and the source of
[OpenSky](https://github.com/saadkamal/opensky) (`507f440`), [Freefall](https://github.com/walidboulanouar/freefall)
(`e96ce3e`), [DeskDive](https://github.com/lymvista/deskdive) (`c170234`) and
[LocalDive](https://github.com/EschatiaLabs/localdive) (`cc99a8b`). None of them was run and no code was copied, so
what they do is as their source and documents say.

**S** Skydive, **O** OpenSky, **F** Freefall, **D** DeskDive, **L** LocalDive.

## The same

| What it does | Who has it | Here |
|---|---|---|
| A small bar over every program, a shortcut, a button | all | side bar button, Ctrl+Alt+J, the command palette |
| Talk hands-free, hold to talk, type instead, mute | S O F D L | all four |
| Choose the microphone and the language; speech read on this computer | O F D L | Settings; whisper.cpp on this computer, or the profile's speech model |
| Everyday commands with no model | O F D L | `grammar.rs`, in Turkish and English |
| A command ends the pause early; speech is read before the pause is over | O F L | both |
| One model that hears your voice and sees the screen itself while you speak, and answers aloud | S D | the live model, when your provider has one; off at first |
| Steps run while the model still writes its answer | S F | each step as its line is complete |
| Several steps in one answer, and an answer that ends the task itself | O F D | up to 12 steps, `finish` |
| A longer answer as text on the screen | S | a card beside the bar, for summaries, lists and steps; the whole page or mail is read for it |
| Correct it or add to it while it works; "then …" waits | S O L | both |
| Stop by word, by button, by Escape twice; by three claps | S O F D L; D | all of them |
| Your own mouse and keyboard win, and it goes on afterwards | S O F L | yes, how soon is a setting |
| Click, double, right and middle click, drag, scroll, type, keys, windows | all | yes |
| Write into a named field, switch a box on or off, choose from a menu or list, drag by name, scroll or wait until something shows | L, by name | the same, `grammar/fields.rs` |
| Controls found by name before by picture, numbers on every control | O F L | yes |
| "Where is …", rings, boxes, circles, arrows, lines, labels, numbered steps | S O F D L | yes, with size and colour to choose |
| Teach me instead of doing it; ask before each step; only tell | S F D L | Show me, Ask first, Only tell |
| "This one" means what you point at | O D | the pointer's place goes with every look |
| Dictation, and typing the last answer where the cursor is | F D | yes |
| Remember and forget; your own instructions | O F D L | yes |
| Routines: learned by watching, written by hand, with blanks | O; F repeats a finished task | yes, edited in Settings |
| "Tell me when …" | D | yes, for two hours at most |
| Keep to one window | O L | yes, the helper itself refuses to leave it |
| A separate browser | O | installed Edge or Chrome with an empty profile |
| Screenshot to the clipboard, screen recording | O F D | yes |
| Wake word | D | yes |
| Answers said aloud, and not taken for a command | F L | yes |
| History and "again" | F D L | yes |
| A self check | O F L | yes |
| Slow, calm pace; looks and places of the bar | S O D | yes |
| Close a drawing by its X | S | rest the mouse on it, then its X |
| Notes for one program, told only while it is in front | F | "in this app remember that …" |
| Choose the screen to look at | O D | "look at screen 2", or Settings |
| A limit on what the model may use | D, in money | in tokens, or in money by the prices you type, for one opening of the bar |
| Start with the computer, the microphone off | O L | Settings, off at first |
| Tools for other agents | F D L over MCP | Computer Use, with the same engine |

## Safety

| Rule | Who has it | Here |
|---|---|---|
| Asks before sending, installing, agreeing, signing out, running a command | S O F D L | yes |
| Paying and deleting need a hand, not a voice | O D | yes |
| What the model says about a step can only make it stricter | O F D | yes |
| Text on the screen is never an instruction | all | yes |
| Nothing is typed into a password field, and it is black in pictures | F on a Mac | yes, and it is not learned either |
| Checks what is on top before a click | L | yes |
| Stops when the same steps keep having no effect | F D | yes, and after 40 answers or 30 minutes |

## Tried in the running app

On 2026-12-23, in a small test window that was kept on top, over Remote Desktop:

| Tried | Result |
|---|---|
| Write into a field, clear it, tick a box, choose from a list and from a menu, scroll until a line shows | done, each in 0.3 to 1.3 seconds, no model |
| Write into a password field | refused, with the reason in the app's language |
| Learn a routine by doing it, a password typed on the way, then run it by its name | every step done again; the password in none of its steps and in no file of the app |
| "Click Send", then "yes" | asked, then sent |
| "Click Delete draft", then "yes", then "no" | still asked after "yes", not deleted |
| Recorded Turkish speech through the microphone and the speech model on this computer: "durdur", and a dictated sentence | stopped what ran; the sentence was typed |
| Fill in a form over the model, its steps arriving one by one | the first field was filled while the model was still writing the rest |
| A step the model says sends something, then "no" | asked, then not done |
| Look again after a step, a plain question, "stop" in the middle of a task | as described |
| "Tell me when the message is gone" | told when the window had changed and the model saw it |
| "In this app remember that …" | kept for the program, and sent to the model only with looks at it |
| "Look at screen 2" on a computer with one | said so, and kept the choice |
| A long piece of research | handed to a chat of the app, which started on it |
| The token limit reached | the model was not asked again, the built-in commands went on |
| A drawing, the mouse resting on it, a click on its X | the X came at once, the drawing went, and the button under it was not pressed |
| Three claps, one window, a separate browser, "tell me when", the self check | as described |
| The live model, with recorded English speech: a question, a step and what follows it, pictures of the window, the user's own mouse, "stop" while it was speaking, a server that refuses | answered aloud 0.4 seconds after the pause; the step was done and its result went back; a picture went while the words were still spoken and after the step; it waited for the mouse and went on; silent at once and the new words arrived whole; the reason was shown |

Apart from the recorded speech and the claps, the commands were given to the app as words already heard. The rows with a
model used a stand-in on the same computer that answers over the same protocol with fixed replies. So they show that the
app does its part, not how well a certain model understands a request. A person's own voice in a real room was not tried.
The live model was not tried with a real provider either, and the protocols of Gemini and Qwen are covered by automatic
tests alone.

## Different on purpose

- **The live model is a choice, not the only way.** Skydive's model hears the sound and watches the screen as video. Here
  such a model must be at your own provider (OpenAI Realtime, Gemini Live or Qwen Omni). It gets the sound as you speak
  and pictures of the window when something changed or the mouse moved elsewhere, about one a second at most, not
  video. It answers once you pause. Without one, speech becomes text first, and any model of your gateway does.
- **Undo is the program's own** (Ctrl+Z), as in all five.
- **You type the prices** a limit in money needs. DeskDive knows those of its own models; the app does not know your
  gateway's.

## What only this one has

A long task can be handed to a chat of the app, which works on while you go on talking.
