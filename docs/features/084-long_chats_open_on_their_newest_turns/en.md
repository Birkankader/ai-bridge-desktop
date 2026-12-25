# Long built-in chats open on their newest turns

A built-in chat that has worked for days keeps every record it ever received in its journal, the provider's raw frames included, and that file can reach hundreds of MB. Opening such a chat used to read all of it and hand all of it to the window. Now it opens on its newest turns, and the rest arrives as you scroll up, the way a long Claude Code chat already did.

## What changes for you

- **A long chat opens fast.** The window gets about 1 MiB of the newest records, always whole turns. The cost of opening no longer grows with how long the chat has run.
- **Nothing is lost.** Scroll up, or use **Load older messages**, and older turns come in until you reach the first message. Every record is still in the journal, unedited.
- **The goal line, the plan and the safety notices are there from the start**, even when the turn that set them is far back. So are the runs listed in the **Subtasks** panel.
- **The up arrow in the composer and the Subtasks panel no longer read the whole file** either.

## What to keep in mind

- **The last turn always comes whole.** A single turn that ran for days with no message in between is as big as it is, and that one turn is still read completely.
- **The Changes bar and the review sheet describe the turns that are loaded**, as they do for a long Claude Code chat. While older turns are not loaded, the bar says its count covers the loaded messages only, and **Load earlier messages** on it brings every older page in, as exporting the chat does; scrolling up brings them in too.
- **Raw records (JSON)** in the chat's ⋮ menu shows the loaded records too, and says so when older ones are not loaded yet.
- **The first time you open a long chat** the app reads the journal once to note where each turn starts, in a small `journal-pages.json` next to it. That file is only a cache: it follows the journal, it is rebuilt if it no longer matches, and deleting it costs one more slow opening. Chats of less than 1 MiB do not get one.
- **Paginate chat history** off (Settings › Chat & notifications, under **Advanced**) loads the complete journal at once, as before.
