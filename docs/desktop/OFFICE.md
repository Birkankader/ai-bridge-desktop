# The Office: who is at their desk, and a token leaderboard

User decision, 2026-12-08 (Turkish, paraphrased): every AI Bridge user of the office shows up in one
2.5D room. Someone whose app is open sits at their desk and works; someone whose app is closed sleeps
with their head on the desk. A token leaderboard says who spends the most, but only the server shows
names: users see the others as `***` and their own row in clear. The feature is on by default, the user
is told about it once, and it can be turned off. The server runs on a machine in the office and its
address is built into the app. The leaderboard is for fun and is updated once a day. Everyone's identity
is their operating-system login, which the user called settled ("herkesin kimliği belli").

User decision, 2026-12-09 (Turkish, paraphrased): the office gets a marketplace. People spend the tokens
they earned there on things for their desk: a monitor, a keyboard, a desk lamp, a mouse, a mouse pad,
anything that can stand on an office desk.

User decision, 2026-12-09 (Turkish, paraphrased): the office gets a chat, not kept for now: people type a
line, it shows as a speech bubble over their figure for everyone, and then it is gone.

User decision, 2026-12-09 (Turkish, paraphrased): people put what they bought on their desk themselves.
The camera turns to the front of the desk and shows it alone, and they arrange the things that can stand on it.

User decision, 2026-12-10 (Turkish, paraphrased): people can do things in the room: click a window and look
outside, go to the water cooler and drink, water a plant. The shop gets two tabs, Office and Desk (the desk
shop as it was). Anyone can buy things for the office and place them; only the one who bought a thing can
move it.

User decision, 2026-12-10 (Turkish, paraphrased): people miss what is said in the office's chat, because a
line shows for a few seconds and is gone. So the Office page gets a list of the recent lines with a count of
the new ones, kept in memory only; the server keeps the lines for about half an hour and sends them to a
client that comes back, still in memory only; and the app listens to the chat whenever the office is on,
counts what came while the Office page was not in view on the rail's Office row, and shows an OS
notification when someone names the user with `@`. This replaces "not kept" of the chat decision above.

User decision, 2026-12-11 (Turkish, paraphrased): setting up the office server is easy but too manual. It is
published as a release of its own, and whoever runs one installs and updates it with one script, without
root.

User decision, 2026-12-15 (Turkish, paraphrased): someone earned an enormous number of tokens with scheduled
tasks that printed prime numbers all day, and nothing stood against that. The office now guards against
cheating ([Fair play](#fair-play)). Whoever owns and runs the server is its admin: there are clothes and
things only an admin can get and wear, so that everyone sees who it is; the admin pages let them step in
on any person in any way; and the admin password is kept more safely, salted and hashed at the least. The
admin's things are designed in Blender. This replaces "it is for fun; nothing is worth cheating for" of the
shop decision above.

User decision, 2026-12-15 (Turkish, paraphrased): a visitor walks around the office on Tuesdays and
Thursdays, the days set on the server, in a shirt and trousers. Things bought for the office can stand
directly in the office too, not only in the separate lounge. The shop sells clothes people wear, and they
are expensive: the jerseys and scarves of Fenerbahçe, Galatasaray and Beşiktaş among many others. The
office gets themes: at New Year snow falls, everyone wears a New Year hat and the visitor dresses as Santa
Claus. (Halloween was given only as an example and is not made.) The visitor's name is not in the
repository: it is set on the server's admin page, which starts with "Hoca".

User decision, 2026-12-25 (Turkish, paraphrased): the office takes over the look of another office the
user drew: its things go into the shop, its New Year tree, decorations and view from the windows into the
room, and rugs like its own. The coffee corner becomes a kitchen, where the robots pick the orders up. Snow
falls outside, and the snow plough goes.

User decision, 2026-12-15 (Turkish, paraphrased): people can send each other gifts. A click on someone's
figure opens a menu with, say, **Send tea**; a robot carries the tea to their desk and leaves it there; the
person drinks it until it is finished, not all at once but a sip, then down, then another, as one would;
when it is finished the same robot comes back for the empties. Gifts cost tokens, come in some variety,
and are protected against abuse.

User decision, 2026-12-22 (Turkish, paraphrased): the office gets a music box. People put on songs from its
list; to do so they buy a coin first. A click on the box, then **Play music**, then a song from the box: it
plays in the whole office, and everyone can turn it down on their own computer. The clients have internet and
the server has none, so the server sends only which song plays and each client plays it from YouTube. Later
that day: the admin edits the list on the admin pages, and the video is not shown, only heard. The app is
used in the user's own office and is not a commercial product, so YouTube's wish for a visible player was set
aside by the user knowingly.
Later that day (paraphrased): the music plays in all of AI Bridge and goes on while the app is open, not only
on the Office page.

User decision, 2026-12-22 (Turkish, paraphrased): more clothes and more things in the shop. The admin can
start a campaign made for the New Year theme, on a **Kampanyalar** (campaigns) page of the admin pages where
the discounts and the freebies are set ([Campaigns](#campaigns)).

User decision, 2026-12-22 (Turkish, paraphrased): the office's foosball table can be played on, against the
computer and in a live match against a colleague. A game takes a coin, the music box's own. As the coins are
played, a quarter of their price goes to another person, whom the admin chooses on the server's pages.

User decision, 2026-12-23 (Turkish, paraphrased): there is to be more to do in the office, with a somewhat fresher
look: people walk about in it, carry its things, and can do something with every one of them
([Walking about](#walking-about)). So a thing is no longer moved only by the one who bought it, as the decision of
2026-12-10 had it: everyone may carry it to another place, unless the office's admin leaves that to its buyer. Only
its buyer puts it away.

User decision, 2026-12-24 (Turkish, paraphrased): the whiteboard is written on on both of its faces, not only on one
([The whiteboard](#the-whiteboard)).

## The pieces

| Piece | Where | What it does |
|------|------|------|
| Office server | `desktop/crates/ai-bridge-office-server` (binary `ai-bridge-office-server`) | Keeps who is in the room, their state, their daily token totals, the daily leaderboard snapshot, and each person's wallet, desk, clothes, look and arrangement of their desk. Masks the leaderboard per caller. Sells the desk shop's items, clothes and the office's things, and keeps where each of those stands. Says which season the room is dressed for and when the office's visitor is there (`src/scene.rs`). Sends gifts from one person to another, paid with tokens, half of each price going to the one it is for, one after another to a desk and within limits. Keeps the snowmen people build while the room is dressed for the New Year, in memory only (`src/snow.rs`). Passes chat lines and what people do in the room between the people in the room, in memory only, and where the figures are that walk about (`src/roam.rs`). Keeps the rules of fair play and decides which tokens count. Keeps the organization's settings its admin uploaded, for every app to take (`src/organization.rs`). Serves the admin pages, behind a login, where the office's admin sees everything with names and steps in |
| Core client | `desktop/crates/ai-bridge-core/src/office/` | Counts this install's tokens per local day (not those of a schedule's turn or of a computer nobody is at), sends presence every few seconds, keeps the last room, leaderboard, shop, look, arrangement, gifts and snowmen for the windows, and passes a purchase, a change of the desk, of the look, of where things stand on the desk or in the office, a gift, a lamp turned on or off, where the user walks and what they do to a snowman on; sends the user's chat lines and what they do in the room and, while the office is on, waits for the others', keeping the recent lines in memory and counting the unread ones |
| Office page | `webview/src/pages/OfficePage/` (`/office`) | The room, drawn with Three.js, with what can be clicked in it and walking about in it, the leaderboard, the shop (the office's things and one's own desk, with arranging it), the figure editor and the chat bar with its bubbles and the recent lines |
| Notice | `webview/src/pages/OfficePage/OfficeNotice.tsx` | Tells the user once that the office is on and what it sends |
| Installer | `scripts/office-server/install.sh`, published as `install-office-server.sh` | Installs, updates and removes the server for the user who runs it, without root, and keeps it running with that user's crontab ([Installing the server](#installing-the-server)) |
| Release | `scripts/release-office-server.sh` (`build.sh office-server-release`) | Publishes the program, its checksum, the installer and the link to the source as prereleases of the app's releases repository |

The app only ever connects out. No window, port or listener is opened on the user's computer for this.

## What is sent, and what is not

Sent to the office server, and nothing else:

- the login name (`USERNAME`, lower case) as the person's id, and a display name (on Windows the account's
  display name, else the login name);
- a random id of this install, so the totals of two computers of one person add up;
- `working` while any agent of the app has a turn running (the same signal that keeps the computer awake),
  else `idle`;
- the app's version;
- this install's token totals per local day for the last 31 days (input and output tokens the built-in
  agent's provider reported, every purpose included, less what the app itself leaves out: the turns a
  schedule started and what was spent while nobody was at the computer, [Fair play](#fair-play));
- unless the user turned it off (Settings › Jira, Bitbucket & Office › **Show my status**, `shareStatus` in
  `office.json`), whether they use the computer or are away from it and what their calendar holds now (below).

**At the computer, away and the calendar** (`ai-bridge-core/src/office/desk.rs`). On Windows the app reads
how long ago the session last had a key press or a mouse move (`GetLastInputInfo`) and whether its screen is
locked (`WTSQuerySessionInformationW`). Within two minutes of the last use, unlocked, a presence says the
user is at the computer (`active`); after ten minutes unused, or at once while locked, it says how many
seconds ago the computer was last used (`awaySeconds`); in between it says neither. The calendar is classic Outlook's, read every ten minutes by
a fixed Windows PowerShell script from an Outlook that is already running (`GetActiveObject`): the app
never starts Outlook, and the new Outlook for Windows, which has no COM object, gives nothing. The script
hands over the start, the end and the kind (busy, or out of office) of each item of the next twelve hours
that was not cancelled or declined, and reads nothing else of it; the app keeps them in memory only and
works out at each presence what holds now. A presence then says the kind and how many seconds until it
ends. The subject, place, organizer, attendees and text of an item never leave Outlook. Turned off, the
app sends none of it, does not run the script, and forgets what it read of the calendar.

Whatever the user shares, and while the office is off too, the app reads the idle time for one more thing:
what the agent spends while the computer has gone unused for half an hour is left out of the totals
([Fair play](#fair-play)), unless the office's admin lets it count. That is decided on the user's computer
and nothing of it is sent: the server sees smaller totals, never when the user was away.

When the user buys something in the shop, puts something on or off their desk, or puts on or takes off
something to wear, the item's id (or the slot's name) is sent with the login name and the install id. When the user saves how their figure
looks, the choices (build, skin, hair and its colour, beard, glasses, headphones, the colours of the top
and the trousers) are sent the same way, and everyone in the office sees them. When the user saves where
the things on their desk stand, the place of each slot they moved (two numbers on the desk top and a
turn) is sent the same way, and everyone sees their desk so.

When the user buys a thing for the office, its id and where it stands in the lounge or among the desks
(two numbers, a turn and, among the desks, `"floor": "office"`) are sent the same way; when they move one of their things or put it away, its number and its new
place (or none). Everyone in the office sees the things that stand there. When the user sends their figure
to a window, the water cooler or a plant, what they do and where (`watch` and `window.1`, say) is sent the
same way, and everyone sees their figure walk there; the server keeps it in memory for a minute and a half
at most, never on disk.

While the user walks about in the office, the app sends some ten times a second where their figure is (two
numbers on the floor and which way it looks), what it does there (`sit` at `item.7`, say) and the number of the
thing it carries, with a random mark of the page that asks. Everyone who has the Office page open sees them walk.
The server keeps only the newest of it, in memory, until the walk ends or nothing was heard for 15 seconds. When
the user turns a lamp or the fire on or off, the thing's number and which of the two are sent the same way, and
the server keeps that the thing is off.

When the user sends someone a gift, the gift's id and the id of the person it is for are sent the same way.
Everyone in the office sees the robot carry it and who it is from. The server keeps the gift until the robot
has taken the empties away, and for a day when the user sent each one, to count the limits.

When the user buys a coin of the music box, only that is sent the same way; when they put a song on, the
song's id. Everyone in the office sees who put it on, and the server keeps it until the song is over. The song
itself comes from YouTube: while one plays, AI Bridge is open on any page and the music is not turned off on that
computer, the page loads YouTube's player, unseen (`https://www.youtube-nocookie.com`), so YouTube sees that computer's
address and which song it plays, as for any embedded video. Nothing of the office or the user is told to it.
With the music turned off on a computer the player is not loaded and nothing is asked of YouTube.

When the user starts a foosball match, the table's id and, against a colleague, that person's id are sent the
same way; when they answer an invitation or leave, the match's. While they play, the app sends the server
some thirty times a second the numbers of the game: from the one who started it where the ball and the rods
are and the score, from the other where their hand holds the rods. The server hands them to the other player
and to whoever watches the room, keeps only the newest of each side, in memory, and writes to disk only who
won against whom and when, for the week's winners.

While the room is dressed for the New Year, when the user rolls a snowball, moves a snowman, stacks one
on another or puts eyes, a nose, a scarf or a hat on one, what they did is sent the same way: the action,
the snowman's number, and for a roll or a move where on the desks' floor (two numbers) and for a roll the
ball's size. Everyone in the office sees the snowmen and who rolled each. The server keeps all of it in
memory only, never on disk: a restart melts it, and so does the end of the season.

When the user writes on a whiteboard of the office, wipes a note off or reports one, the text, the pen and the
whiteboard's number, or the note's number, are sent the same way. Everyone in the office reads the note with
its writer's name. The server keeps it on disk (`office.json`) for seven days, or until it is wiped off, and its
admin sees who wrote what and who reported it.

When the user says something in the office's chat, that line is sent with the login name and the install
id, and everyone in the room sees it over the user's figure and in the list of recent lines. The server
keeps it in memory for half an hour at most, so that a client that comes back for it finds it, and never
writes it to disk or a log. While the office is on the app asks the server for what the others say, and
keeps the lines of the last half hour in memory for the Office page; nothing of the chat is written to
disk, and a line is never logged.

When the server has settings of the organization that this computer does not have, or others than it has, the
app asks for them with the login name and the install id, and nothing else ([below](#post-v1organization)).

Never sent: the text of the app's chats with an agent, prompts, file or project names, models, endpoints,
keys.

Turning the office off sends `leave`, and the server forgets that install's presence and token totals. A
person with no install left is gone from the room and the leaderboard. Turning it on again sends the 31
days the install still has.

## Protocol `/v1`

Plain HTTP and JSON (`Content-Type: application/json`), UTF-8. A body is at most 64 KiB. Every request
and answer carries `"protocol": 1`; a server answers a request with a higher protocol with 400.

### `POST /v1/presence`

```json
{
  "protocol": 1,
  "user": "bkader",
  "name": "Birkan Kader",
  "install": "0b6f0d8e-2a7c-4b38-a0a6-7f9c0e6d1f52",
  "state": "working",
  "app": "0.67.0",
  "usage": { "2026-12-08": { "input": 120345, "output": 8812 } },
  "active": true,
  "calendar": { "busy": "meeting", "endsInSeconds": 1500 }
}
```

- `user`: 1 to 64 characters of letters, digits, `.`, `-`, `_`, `@` and `\`, compared in lower case.
- `name`: 1 to 80 characters, control characters refused.
- `install`: 1 to 64 characters of letters, digits and `-`.
- `state`: `working` or `idle`.
- `app`: up to 32 characters, optional.
- `usage`: at most 40 entries, each key a date `YYYY-MM-DD`, each value `input` and `output` as
  integers from 0 to 10^13. Totals are cumulative for that day: the server keeps, per person, install and
  day, the larger of what it has and what came, so a repeat or a reordered request changes nothing.
- `active`: optional, `true` or `false`: whether the user used the computer in the last two minutes (and
  its screen is not locked). Absent means `false`, as from an app that does not say.
- `awaySeconds`: optional, a whole number: while the user is away from the computer, how many seconds ago
  it was last used. Absent while they are at it, and from an app that does not say. Never with `active`.
- `calendar`: optional: what the user's calendar holds now, `busy` `meeting` or `outOfOffice` and
  `endsInSeconds`, a whole number. A `busy` the server does not know is read as no calendar, so a newer
  app still talks to it. `active` is kept in memory only too. `awaySeconds` and `calendar` are relative to
  the request, so the two computers' clocks never need to
  agree; the server turns them into times on its own clock, keeps them in memory only, never in its data
  file, and lets a new reading that strays by less than a minute keep the time it had, so labels do not
  move by the request's few seconds.

Answer `200`:

```json
{
  "protocol": 1,
  "now": 1765190000000,
  "every": 15,
  "people": [
    { "id": "bkader", "name": "Birkan Kader", "state": "working", "since": 1765189000000, "you": true, "seat": 0 },
    { "id": "ayilmaz", "name": "Ayşe Yılmaz", "state": "offline", "since": 1765100000000, "seat": 1 }
  ],
  "leaderboard": {
    "asOf": "2026-12-07",
    "computedAt": 1765141200000,
    "periods": {
      "day":   [ { "rank": 1, "tokens": 912000 }, { "rank": 2, "tokens": 450000, "you": true, "name": "Birkan Kader" } ],
      "week":  [ ],
      "month": [ ]
    }
  }
}
```

- `every`: seconds until the next presence, 5 to 300. The client sends earlier when its state changes.
- `people`: everyone in the room. `state` is `working` or `idle` from the newest presence of any of the
  person's installs within the last 45 seconds (`working` wins), else `offline`. `since` is when the state
  began, for `offline` the last presence. A person not seen for 30 days is left out.
- `people[].away`: `{ "since": <ms> }` while every install of the person in the room says they are away,
  `since` the latest of the moments those computers were last used; absent otherwise. `people[].calendar`:
  `{ "busy": "meeting", "until": <ms> }` while an install in the room says the calendar holds something
  and it has not ended, out of office before a meeting and of two of a kind the later end; absent
  otherwise. `people[].active`: `true` while one install of the person in the room says they used the
  computer in the last minutes, absent otherwise; never with `away`. All three are sent whatever the
  `state`: the client decides what to show (below).
- `people[].seat`: the person's own seat in the room, from 0; no two people in `people` share one. A person
  keeps their seat while they are listed, asleep included, so someone coming or going never moves anyone
  else. A newcomer, and someone who comes back to find their old seat taken, gets the lowest seat nobody
  listed holds; a person who left (`/v1/leave`) or is no longer listed keeps their claim until a newcomer
  takes the seat. A client seats someone without a `seat` (a server older than seats) at the lowest seat
  left, in the order of ids. The room is drawn with room for the highest seat, so a seat left empty stays
  an empty desk. `now` is the server's clock: clients run the room on it (below).
- `leaderboard`: `null` until the first snapshot. `asOf` is the last whole day (yesterday on the server's
  calendar); `day` is that day, `week` the 7 days ending on it, `month` the 30. Each list is every person
  with more than zero tokens (input plus output), highest first, rank shared on a tie (1, 1, 3). **Only the
  caller's own row carries `name` and `you`**; every other row is a rank and a number. The masking is the
  server's: no other name ever leaves it on this path.
- `people[].desk`: per slot, the item the person put on their desk, absent when they put nothing there.
  Everyone's desk is public, like their state.
- `shop`: the caller's own shop (below), absent from a server older than the shop. A client that gets
  no `shop` shows no shop.
- `people[].look`: what the person chose for their figure (below), absent while they chose nothing; their
  figure then follows from their id. Public, like their desk.
- `look`: the caller's own look, `{}` while they chose nothing, absent from a server older than looks. A
  client that gets no `look` offers no figure editor.
- `people[].arrangement`: where the person put the things on their desk (below), absent while everything
  stands in its standard place. Public, like their desk.
- `arrangement`: the caller's own arrangement, `{}` while everything stands in its standard place, absent
  from a server older than arranging. A client that gets no `arrangement` offers no **Arrange my desk**.
- `roomItems`: the things bought for the office (below): every one that stands in the lounge, and the
  caller's own put away. Absent from a server older than them; a client that gets none offers no Office
  side of the shop. A thing that is turned off has `"off": true`.
- `roam`: `{ "roamers": [ … ], "carry": true }`: who walks about now and whether everyone may carry the office's
  things, as [`POST /v1/roam`](#post-v1roam) says it. Absent from a server older than walking about; the user can
  still walk then, seen on their own computer only.
- `people[].interaction`: the person's newest interaction (below) of the last 90 seconds, absent while there
  is none, so a computer that opens the room in the middle of one shows it too.
- `people[].admin`: `true` for an admin of the office, absent for everyone else and from a server before
  admins. Public, though the room names an admin like everyone else: it decides only what their shop and
  figure editor offer.
- `people[].wear`: per slot (`top`, `skirt`, `scarf`, `hat`), what the person wears, absent while they wear
  nothing bought. Public, like their desk. The caller's own is in `shop.equipped` too.
- `theme`: the season the room is dressed for, `newyear`, absent while there is none or from a server
  before themes. A theme the app does not know is drawn as none.
- `visitor`: `{ "name": "Hoca", "since": <ms>, "until": <ms>, "talkMinutes": 10 }` while the office's visitor is there
  (today is one of their days and the server's clock is within their hours), absent otherwise. `since` and
  `until` are the visit's start and end on the server's clock; the visitor's walk follows from them.
- `gifts`: every gift under way, in the order of their ids, each
  `{ "id": 7, "item": "gift.tea", "from": "bkader", "to": "ayse", "start": <ms>, "lasts": 180, "tokens": 500000 }`.
  Public, as the robot that carries it is. `start` is when it was sent, or when the gift before it to the
  same desk ends; the robot brings it within 30 seconds of `start`, it is drunk or eaten for `lasts`
  seconds, and the robot takes the empties away in 60 more, after which the gift is gone from the list.
  `tokens` is what the gift brought the one it is for, half its price when it was sent; absent while it
  brought nothing (a free gift, and a gift from a server before gifts brought tokens). An empty list while
  there is none; absent while the admin has turned gifts off and from a server before gifts, and the room
  then offers none.
- `music`: the music box for the caller,
  `{ "coinPrice": 2000000, "coins": 1, "songs": [ { "id": "take.on.me", "title": "Take On Me", "artist": "a-ha", "video": "djV11Xbc914", "seconds": 244 } ], "plays": [ { "id": 7, "song": "take.on.me", "by": "bkader", "start": <ms>, "seconds": 244 } ] }`.
  `coinPrice` is one coin's price in tokens (with `--price-percent` counted in), `coins` the caller's own.
  While a campaign makes a coin cheaper, `coinWas` is its price without the campaign.
  `video` is a YouTube video's id, never an address: a client checks its shape and makes the address itself.
  `plays` is public: the song that plays and the ones waiting, in order, each with who put it on and its
  `start` on the server's clock. A song is over `seconds` after its `start` and then gone from the list.
  Absent while the admin has turned the box off and from a server before it, and the room then has no box.
- `foosball`: the foosball table for the caller,
  `{ "coinPrice": 2000000, "coins": 1, "keeper": "adeniz", "share": 25, "matches": [ { "id": 4, "table": 3, "by": "bkader", "to": "adeniz", "stage": "playing", "since": <ms>, "score": [2, 1] } ], "wins": [ { "id": "bkader", "wins": 3 } ] }`.
  The price and the coins are the music box's. `keeper` gets `share` percent of every coin played; both are
  absent while nobody does. `matches` is public: the invitations that wait (`stage` `invited`) and the matches
  under way (`playing`), `table` the id of the thing of the office, `to` absent against the computer, `score`
  the goals of `by` and of the other. `wins` lists the five people with the most wins over someone else in the
  last seven days. Absent while the admin has closed the table and from a server before foosball.
- `snowmen`: while the room is dressed for the New Year (`theme` `newyear`), every snowman in the office,
  in the order of their ids, an empty list while none stands; absent otherwise, and from a server before
  snowmen, and the room then offers none. Each is
  `{ "id": 7, "x": 3.12, "z": 0.84, "balls": [ { "r": 0.3, "x": 3.12, "z": 0.84 } ], "parts": ["eyes", "nose"], "by": "bkader", "at": <ms> }`:
  `id` the number the server gave it (from 1, never given twice while the server runs); `x` and `z` where
  it stands on the desks' floor, in the frame of a thing placed with `"floor": "office"` (from 0 to 40 and
  0 to 240, to the centimetre); `balls` one to three, the bottom one first, each with its radius `r` (0.06
  to 0.32, to the millimetre) and where it was rolled (to the centimetre), so a stacked snowman leans the
  way its balls were put together; `parts` what it wears, of `eyes`, `nose`, `scarf` and `hat`, in that
  order; `by` who rolled its bottom ball; `at` when it last changed. Public, like the room's things. The
  server keeps them in memory only: a restart melts them all, and so does a theme that is no longer the
  New Year's.
- `plow`: while the room is dressed for the New Year, the snow plough, `{}` until someone sends it out;
  absent otherwise, and from a server from before it was sent out by people. `start` is when it last set
  out (milliseconds on the server's clock), `by` who sent it, `before` when it had set out the time before
  that, and `trail` where snowballs were pushed along the floor in the last 15 minutes, oldest first, at most
  400 places: `[x, z, r, at]`, the middle of the ball and its radius in centimetres and when, in seconds
  on the server's clock. In memory only. Only apps from before the garden show it: a later one reads
  neither it nor `trail`, and sends no `plow`.
- `board`: what is written on the office's whiteboards,
  `{ "maxChars": 80, "maxNotes": 8, "maxEach": 3, "days": 7, "notes": [ … ], "back": [ … ] }`, absent while the
  admin has writing turned off and from a server from before it. `notes` are the ones on the whiteboards'
  fronts and `back` the ones on their backs, a list of its own so that an app from before the backs does not
  draw them on the front; a server from before them sends no `back`, and an app then offers the front alone.
  `maxNotes` is for one face, `maxEach` for one person on both faces of a whiteboard. Each note is
  `{ "id": 4, "board": 12, "by": "bkader", "name": "Birkan Kader", "text": "…", "pen": "blue", "at": <ms>, "erasable": true }`:
  `board` the number of the thing it is written on, `pen` `black`, `blue`, `red` or `green`, `erasable`
  whether the caller may wipe it off (absent when not). A note is left out for the one who reported it, for
  everyone once two people did, and while its writer is closed out of the office.
- `bowls`: the cats' two bowls, `food` and `water`: `{ "id": "food", "lasts": 14400, "at": <ms>, "by": "bkader" }`.
  `lasts` is how many seconds a full bowl takes to empty, `at` when it was filled and `by` by whom; both are
  absent for a bowl nobody filled yet, which is empty. Absent from a server from before the cats, and the
  app then draws neither cats nor bowls.
- `organization`: the version of the organization's settings the server has, `""` when it has none, absent from
  a server from before them. An app that keeps another version asks for them with `POST /v1/organization`.

A person the admin closed the office to gets `403` with `code` `banned` instead, and so on every other
request; nothing of their presence or usage is taken. The app then shows nothing of the room, says so, and
asks again every two minutes, so the office opens by itself when the admin opens it.

### The shop's answer

`shop`, in the presence answer and in every answer of the two shop requests:

```json
{
  "items": [ { "id": "monitor.dual", "slot": "monitor", "price": 90000000 } ],
  "wallet": { "earned": 48000000, "spent": 3000000, "balance": 45500000, "received": 500000 },
  "owned": [ "mousepad.basic" ],
  "equipped": { "mousepad": "mousepad.basic", "mousepad.2": "mousepad.basic" },
  "copies": { "mousepad.basic": 1 },
  "creditDays": 31,
  "fairPlay": { "dailyCap": 30000000, "today": 4200000 }
}
```

- `items`: everything the server sells, in its order. `id` is `<slot>.<name>`, `price` is in tokens at this
  server (after `--price-percent`). A thing for the office carries `"area": "room"`, something to wear
  `"area": "wear"`, a gift `"area": "gift"` with `lasts`, the seconds it is drunk or eaten (slots `drink`
  and `food`); a thing for a desk has no `area`. The desk requests refuse a thing for the office with
  `wrongArea`, and the office's requests a thing for a desk or to wear. A gift is only ever sent
  (`/v1/gift`): buying it is `wrongArea`, putting it on a desk, wearing or arranging it `unknownSlot`.
  While a campaign makes something cheaper, `price` is what it costs now and `was` what it costs without the
  campaign; an app that does not know `was` still shows and pays the right price. `"season": "newyear"` marks
  the things made for New Year, absent for the rest. `"colors": ["brown", "purple", …]` marks a desk's thing
  that comes in colors, absent for the rest: it is bought once and put on in any of them
  ([below](#post-v1shopequip)).
- `campaigns`: the campaigns that run now ([Campaigns](#campaigns)), absent while none does. Each has its
  `id`, its `name`, `until` (its last day, `YYYY-MM-DD`, absent while it has none), `percent` (0 when it only
  gives things), `spent` (the caller's tokens spent while it ran) and `freebies`: `{ "item": "deco.snowglobe",
  "at": 0, "got": true }`, where `item` is an id of the shop or `coin` for a coin of the music box, `at` the
  tokens to spend for it and `got` whether the caller has had it.
- `wallet`: the caller's tokens. `earned` is every token ever credited, `spent` what purchases and the
  gifts they sent took, `received` what came with the gifts others sent them (half of each price; 0 while
  none, absent from a server before gifts brought tokens), `balance` what is left to spend: what was
  earned and received, less what was spent. What came with gifts is never usage: it is in no leaderboard
  and in nothing `fairPlay` counts.
- `owned`: the items the caller bought. `equipped`: per slot, the owned item on their desk or worn (the
  slots `top`, `skirt`, `scarf` and `hat`; no slot is both). A desk's slot has eight copy slots beside it,
  `<slot>.2` to `<slot>.9` (`lamp.2`), which hold more of the same kind; clothes and gifts have none.
- `copies`: per item of `owned`, how many more of it the caller owns than the first, at most 8 (nine of
  one thing in all); `{}` while there are none. Only a desk's thing has copies. Absent from a server
  before copies, which reads as none.
- `creditDays`: how many days back usage is credited (below).
- `fairPlay`: what counts for the caller ([Fair play](#fair-play)), absent from a server before the rules.
  `dailyCap`: the most tokens of one day that count, absent while there is no ceiling. `today`: the
  caller's tokens of the server's today that counted so far. `frozen`: `true` while the admin has stopped
  the caller's tokens from counting. `updateNeeded`: `true` while the caller's app is older than the one
  the office asks for, so its tokens do not count. `countsUnattended`: `true` while the admin lets what an
  agent spends at a computer nobody is at count, which tells the app not to leave it out. The last three
  are absent otherwise.
- `admin`: `true` for an admin of the office, absent for everyone else. An admin's `items` also list the
  admin's own things, each with `"only": "admin"` and a price of 0; nobody else's list has them. A thing that
  is only given (`"only": "given"`, a price of 0) is in the `items` of whoever has it, so their app knows it,
  and in nobody else's, an admin's included.

### `POST /v1/shop/buy`

`{ "protocol": 1, "user": "bkader", "install": "…", "item": "lamp.lava" }` → `200 { "protocol": 1,
"shop": { … } }`. Takes the price from the wallet, adds the item to `owned` and puts it on the desk in its
slot, replacing what was there (which stays owned). Something to wear is put on the same way.

Two more fields are optional, for more than one of a kind on a desk:

```json
{ "protocol": 1, "user": "bkader", "install": "…", "item": "lamp.lava", "slot": "lamp.2",
  "place": { "x": -0.6, "z": 0.1, "turn": 0.5 } }
```

- Without `slot`, as above: the item's own slot, and an item owned already is refused with `owned`, so
  an app from before copies never buys a second by mistake. A `place` without a `slot` is `400`.
- With `slot`, for a desk's thing: `slot` is the item's own slot or one of its copy slots (`lamp` or
  `lamp.2` to `lamp.9` for a lamp), else `wrongSlot`; a name that is no desk's slot at all is
  `unknownSlot`. An item not owned yet is bought as above. One owned already is bought once more, as a
  copy: `copies` grows by one, up to 8, and one more is `tooManyCopies`. Either way the price is taken,
  and the item goes in `slot`, replacing what was there (which stays owned).
- `place` is where it stands on the desk, checked as one place of an arrangement ([below](#post-v1deskarrange)):
  the caller's arrangement keeps it as the place of `slot`, made if they had none; the arrangement's limit
  of 64 slots holds, and a place for a 65th is `tooManyPlaces`. Without `place` the slot's place stays as
  it was.
- With `slot`, for something to wear: `slot` must be its own slot (`wrongSlot` otherwise), clothes have
  no copies (one owned already is still `owned`), and a `place` is `400`.
- A thing for the office or a gift is `wrongArea`, as above.

A server from before copies does not read `slot` or `place`: it buys into the item's own slot, and
answers `owned` for an item owned already.

### `POST /v1/shop/equip`

`{ "protocol": 1, "user": "bkader", "install": "…", "slot": "lamp", "item": "lamp.lava" }` → `200`, as
above. Puts an owned item on the desk, or on the person for a slot to wear; `"item": null` (or no `item`)
takes the slot's item off. Nothing is sold back.

`slot` may be a copy slot (`lamp.2`), and the item's own slot must be its base (`lamp`), else
`wrongSlot`. An item may stand in as many of its slots as the caller owns of it (one, and one more per
copy): putting it in one more is `notOwned`. An optional `place`, checked as for a buy, is kept as the
slot's place in the caller's arrangement; it is `400` with `"item": null` and for a slot to wear.
Taking a copy slot's item off forgets that slot's place too; the own slot's place stays, for the next
thing put there.

An item with `colors` is put on in one of them as `<item>.<color>` (`mousepad.leopard.purple`), here and as
the `item` of a buy; its own id is its first color, and naming that one is kept as the own id. Putting it in
the slot it is in, in another color, changes the color and costs nothing. `owned`, `copies` and the price
know only the item's own id, so one in another color is still the same item: a second one on the desk needs
a copy. `equipped` and everyone's `desk` carry the id with the color; an app from before colors does not
know the item and leaves its slot as it was. A color the item does not come in is `unknownItem`.

A dress goes in the slot `top` and covers `skirt` (`covers` in `catalog.json`, not in the shop's answer).
Putting one on, bought or owned, takes the skirt off, and putting a skirt on takes the dress off; both stay
owned. Something given is put on only where nothing it cannot be worn with is on.

`item` and `slot` are 1 to 48 characters of lower-case letters, digits and `.`; anything else is `400`. A
request the shop says no to is `{ "protocol": 1, "error": "<reason>", "code": "<code>" }`:

| `code` | Status | When |
|------|------|------|
| `unknownInstall` | 403 | The server does not know the install: it has sent no presence yet, or it left |
| `unknownItem` | 404 | The server does not sell that id |
| `unknownSlot` | 404 | No item of the server goes in that slot: none of a desk's slots, their copy slots or the slots to wear |
| `wrongSlot` | 409 | The item goes in another slot |
| `owned` | 409 | The item was bought before, and the buy names no slot or it is something to wear |
| `notOwned` | 409 | Equipping an item the caller has not bought, or in more slots than they own of it |
| `notEnough` | 409 | The balance is less than the price |
| `wrongArea` | 409 | A thing for the office asked of a desk, or a thing for a desk asked of the office |
| `unknownThing` | 404 | No thing in the office has that number |
| `notYours` | 409 | Moving or putting away a thing someone else bought |
| `roomFull` | 409 | The office holds 60 things already |
| `tooMany` | 409 | The caller has 10 things in the office already, put away ones included |
| `tooManyCopies` | 409 | Buying one more of a desk's thing the caller owns nine of already (the first and 8 copies) |
| `tooManyPlaces` | 409 | A `place` for a slot the caller's arrangement does not name, while it names 64 slots already |
| `adminOnly` | 403 | Buying, putting on the desk or placing a thing only an admin of the office may have |
| `notForSale` | 403 | Buying a thing the office's admin only gives |
| `muted` | 403 | Saying something in the chat after the admin took the caller's voice there |
| `banned` | 403 | Any request of a person the admin closed the office to |
| `noSnow` | 409 | A snowman request while the room is not dressed for the New Year |
| `unknownSnowman` | 404 | No snowman has that number |
| `tooTall` | 409 | Stacking would make a snowman of more than three balls |
| `snowFull` | 409 | A roll while 40 snowmen stand and every one of them is stacked or dressed |
| `plowBusy` | 409 | The snow plough was sent out less than five minutes ago |
| `boardOff` | 409 | The admin turned writing on the whiteboards off |
| `noBoard` | 404 | No whiteboard that stands in the office has that number |
| `boardFull` | 409 | Eight notes are on that face of the whiteboard |
| `tooManyNotes` | 409 | Three notes on the whiteboard, both faces together, are the caller's |
| `badWords` | 409 | The note has a word that does not go on the whiteboard, or says what a hidden note says |
| `unknownNote` | 404 | No note has that number |

### `POST /v1/look`

`{ "protocol": 1, "user": "bkader", "install": "…", "look": { "body": "woman", "hairStyle": "ponytail",
"hairColor": "#a8452f" } }` → `200 { "protocol": 1, "look": { … } }`, the look as the server now keeps it.
Replaces the caller's look as a whole; `{}`, `null` or no `look` takes it away. A server that does not know
the install answers `403` with `unknownInstall`, as the shop does.

The server keeps a look as named choices and does not know what they mean: at most 16, each key 1 to 24
ASCII letters and digits starting with a letter, each value 1 to 24 characters of ASCII letters, digits,
`#`, `.` and `-`; anything else is `400`. The app reads `body` (`woman`, `man`, `neutral`), `skin`,
`hairColor`, `shirt` and `pants` (`#rrggbb`), `hairStyle` (`short`, `bob`, `bun`, `ponytail`, `curly`,
`long`, `spiky`, `beanie`, `none`), `glasses` (`none`, `round`, `square`), `beard` (`none`, `stubble`,
`full`, `mustache`; drawn on a man only) and `headphones` (`on`, `off`). A choice it does not know, or a
value it cannot draw, falls back to the one from the person's id, so a newer app breaks no older one.

Two choices are an admin's own: `crown` (`gold`) and `cape` (`royal`). The server keeps them only from an
admin and leaves them out, without a refusal, from anyone else; it also leaves them out of what it sends
for someone who is no longer an admin, though it keeps them for the day they are one again.

### `POST /v1/chat`

`{ "protocol": 1, "user": "bkader", "install": "…", "text": "kahve?" }` → `200 { "protocol": 1,
"message": { "id": 1765190000123, "user": "bkader", "text": "kahve?", "at": 1765190000456 } }`, the
message as everyone gets it. `text` is trimmed and must then be one line of 1 to 280 characters (counted
as Unicode characters, not bytes) without control characters; anything else is `400`. A server that does
not know the install answers `403` with `unknownInstall`; a person who sent five lines within the last ten
seconds gets `429` with `tooFast`. `at` is the server's clock in milliseconds.

### `POST /v1/chat/wait`

`{ "protocol": 1, "user": "bkader", "install": "…", "after": 1765190000122 }` →
`200 { "protocol": 1, "messages": [ … ], "newest": 1765190000123, "room": false }`. A long poll: it answers at once with
the messages whose `id` is greater than `after`, oldest first, or, when there are none, holds the request
up to 25 seconds and answers with what came meanwhile, or an empty list. `newest` is always the newest id
the server has given. `after: null` (or none) answers at once with no messages and the newest id, so a
client that starts learns where the room is without being sent what was said before it came. With
`"recent": true` as well, it answers at once with the lines the server still keeps (the newest 300 of the
last half hour, oldest first, never an interaction), so a client's history starts with what was said while
it was away; a server from before `recent` ignores it and answers no messages. `recent` must be `true` or
`false` when it is there, else `400`. An `after` greater than the newest id (the server started again with
its clock behind) is answered at once too, and the client goes on from `newest`. The same
`403 unknownInstall` as above; while 256 waits are held the server answers `503` with `busy`.

`room: true` says that something the presence answer tells is new since `after`, and everything anyone does in
the office counts: someone came, left, or started or stopped working; a thing was bought, put on a desk, placed,
carried away or switched; a desk was arranged, a figure changed, a gift sent, a song put on, a match begun; a
snowman was rolled or dressed, the plough sent out, a note written, wiped off or hidden; the admin saved a
setting. A presence that changes nothing others see wakes nobody. It takes an id of its own, answers the waits
held at once, usually with no messages, and the app then sends its presence at once instead of up to 15 seconds
later, at most twice a second however much goes on. So the room is the same for everyone within a moment, and
what moves in it runs on the server's clock. A server from before it sends no `room`, and a client from before
it goes on from `newest`.

`id` grows by one a message from the server's start time in milliseconds, so ids keep growing across a
restart. A server older than chat answers both with `404` and no `code`.

### `POST /v1/desk/arrange`

```json
{
  "protocol": 1,
  "user": "bkader",
  "install": "…",
  "arrangement": {
    "mouse": { "x": -0.3, "z": 0.16, "turn": 0.52 },
    "monitor": { "x": 0.12, "z": -0.22, "turn": 0 }
  }
}
```

→ `200 { "protocol": 1, "arrangement": { … } }`, the arrangement as the server now keeps it. Replaces the
caller's arrangement as a whole; `{}` or `null` puts everything back in its standard place. `arrangement`
itself must be there, so a misspelt field never resets a desk. A server that does not know the install
answers `403` with `unknownInstall`, as the shop does; a slot no item of the server is in, and a slot to
wear, is `404` `unknownSlot`.

An arrangement says, per slot, where the thing in that slot stands on its owner's part of the desk, in the
seat's own frame: the middle of the desk top is the origin, `x` runs along the desk, `z` toward the person,
and `turn` is radians about the vertical, anticlockwise seen from above (three.js's `rotation.y`). A seat
on the far side of a desk is that frame turned by π, so the numbers mean the same at every seat. The desk
top of one person is 1.7 wide and 0.8 deep, so the server takes at most 64 slots, each named as a shop
slot is (1 to 48 lower-case letters, digits and `.`), each named once, with `x` from -0.85 to 0.85, `z`
from -0.4 to 0.4 and `turn` from -π to π, all finite numbers; anything else is `400`. Other fields of a
place are not kept. A slot the arrangement does not name stands in the app's standard place, and the
place of a slot belongs to whatever item is in it, the plain one included. A copy slot (`lamp.2` to
`lamp.9`) is arranged as any desk's slot is, and the shop's requests may set one slot's place too
(`place` in a buy or an equip); a copy slot's place is forgotten when its item is taken off.

### `POST /v1/room/buy`

`{ "protocol": 1, "user": "bkader", "install": "…", "item": "seating.sofa", "place": { "x": 2.4, "z": 1.1,
"turn": 0 } }` → `200 { "protocol": 1, "shop": { … }, "roomItems": [ … ], "bought": 7 }`. Takes the price from
the wallet and stands a new thing at `place` in the lounge; `bought` is its number. One person may buy the
same thing more than once. Refusals as the shop's, with `wrongArea`, `roomFull` and `tooMany`.

A thing for the office is `{ "id": 7, "item": "seating.sofa", "owner": "bkader", "place": { … } | null }`:
`id` is the number the server gave it (from 1, never given twice), `owner` the person id of who bought it.
A place is in the lounge, which the app draws beside the desks' floor, on its right: `x` from where the
desks' floor ends toward the right, from 0 to 6, `z` from the back wall forward, from 0 to 6.4, and `turn`
radians about the vertical as on a desk; all finite numbers, anything else is `400`. A place with
`"floor": "office"` is among the desks instead: `x` from the desks' floor's left wall, from 0 to 40, `z`
from its back wall, from 0 to 240, so it stays by the same walls when rows are added in front. The server
checks only those limits; the app keeps a thing off the desks and the walkways (below). Any other `floor`
is `400`, and `null` or none is the lounge. A server before `floor` drops it and stands the thing in the
lounge.

### `POST /v1/room/place`

`{ "protocol": 1, "user": "bkader", "install": "…", "id": 7, "place": { "x": 1, "z": 3, "turn": 1.57 } }` →
`200 { "protocol": 1, "shop": { … }, "roomItems": [ … ] }`. Stands a thing of the office at `place`, whoever
bought it; `"place": null` puts one of the caller's own away (still theirs, listed only to them, drawn nowhere).
`notYours` for putting away what someone else bought, and for moving it while the admin leaves that to the buyer;
`carried` while someone else has it in their hands ([walking about](#post-v1roam)); `unknownThing` for a number no
thing has, someone else's that is put away included. A person moves other people's things and turns things on and
off at most 30 times a minute together, else `429` with `tooFast`. Nothing is sold back.

### `POST /v1/room/switch`

`{ "protocol": 1, "user": "bkader", "install": "…", "id": 7, "on": false }` → the answer of `/v1/room/place`.
Turns a lamp or the fireplace off or on for everyone, whoever bought it; it stays so on disk, as `"off": true` on
the thing, absent while it is on. Anyone may. `noSwitch` for a thing with nothing to turn off, `unknownThing` and
`tooFast` as above. A server older than it answers `404` with no `code`.

### `POST /v1/roam`

`{ "protocol": 1, "user": "bkader", "install": "…", "tab": "…", "start": true, "pose": { "x": 6.2, "z": 3.1,
"heading": 1.57, "doing": { "kind": "sit", "target": "item.7" }, "carry": 9 } }` → `200 { "protocol": 1, "now": <ms>,
"roamers": [ { "id": "bkader", "x": 6.2, "z": 3.1, "heading": 1.57, "doing": { "kind": "sit", "target": "item.7",
"since": <ms> }, "carry": 9, "at": <ms> } ], "carry": true }`. One exchange of [walking about](#walking-about).

- `tab`: 1 to 64 characters, a mark the page made for itself. Of two windows of one person the one that sent
  `start` last walks; the other is answered `"taken": true`, and what it said is not kept.
- `pose`: where the caller's figure is, on the floor of the office: `x` from the desks' left wall and on into the
  lounge, `z` from the back wall, in metres; `heading` in radians. `doing` is what it does and where, two words of
  at most 96 characters the server does not know, and `carry` the number of the thing in its hands. Absent when the
  page only asks who walks; `"end": true` instead when the figure is back at its desk.
- `roamers`: everyone who walks about, in the order of their ids, the caller included; `at` is when it last
  changed on the server's clock, `doing.since` when it began. Someone not heard of for 15 seconds is no longer in it.
- `carry` beside it: whether everyone may carry the office's things.

A thing is in one person's hands at a time. A `carry` the caller may not have (someone else carries it, it is put
away, or the admin leaves carrying to the buyer) is left out of their entry, by which their app knows to let go of
it. Nothing of it is on disk. `403` with `unknownInstall` and `banned` as elsewhere; a server older than it answers
`404` with no `code`.

### `POST /v1/interact`

`{ "protocol": 1, "user": "bkader", "install": "…", "kind": "drink", "target": "cooler" }` →
`200 { "protocol": 1, "interaction": { "id": 1765190000124, "user": "bkader", "kind": "drink",
"target": "cooler", "at": 1765190000460 } }`. Someone sends their figure somewhere in the room to do
something. `kind` is 1 to 24 lower-case letters and digits starting with a letter, `target` 1 to 48
lower-case letters, digits and `.`; the server knows only `fill` and the app draws them all: `watch` at
`window.<n>` (the windows of the back wall, numbered from the left, the lounge's last), `drink` at
`cooler`, and `water` at `plant.back`, `plant.front` (the two big plants in the corners) or `item.<id>`
(a plant bought for the office), and `fill` at `bowl.food` or `bowl.water`, by which the server also keeps
the bowl full from now on (`pets.rs`; within 30 seconds of the last time it changes nothing). An interaction goes into the chat's log as an entry without `text`, so
`/v1/chat/wait` hands it to every client with the lines, and a client from before them passes it by. It
stays in the log for two minutes (the newest 100) and is never in a `recent` answer, so a walk that is over
is not walked again. Four
interactions a person in 30 seconds at most, else `429` with `tooFast`; `403 unknownInstall` as above. A
server older than interactions answers `404` with no `code`.

### `POST /v1/gift`

`{ "protocol": 1, "user": "bkader", "install": "…", "to": "ayse", "item": "gift.tea" }` →
`200 { "protocol": 1, "shop": { … }, "gift": { "id": 7, "item": "gift.tea", "from": "bkader", "to":
"ayse", "start": 1765190000460, "lasts": 180, "tokens": 500000 }, "gifts": [ … ] }`. Sends a gift of the
shop to someone else in the office, paid with the caller's tokens: `shop` is the caller's after it, `gift`
the new one and `gifts` every gift under way, as in a presence answer. `to` is checked like `user`.

The caller pays the whole price, and half of it, rounded down, goes to the one it is for at once: it is
added to their wallet's `received` (a wallet is made for them if they had none) and is the gift's
`tokens`. A tea of 1,000,000 tokens brings its recipient 500,000; a free gift brings nothing. What came
with a gift is spent like any other token but is never usage: it is in no leaderboard and does not count
against the day's ceiling.

A gift goes to a desk only while its person sits there as the room draws them: an install of theirs in
the room, not shut out, and not away from the desk (someone whose agent is working sits at it whatever
their computer says). A desk takes one gift at a time: a gift sent while another is under way starts when
that one ends, so the robot never brings two at once. The checks, in their order:

| Answer | `code` | When |
|------|------|------|
| `403` | `unknownInstall`, `banned`, `muted` | As for the chat: a muted person cannot send gifts either |
| `403` | `giftsOff` | The admin has turned gifts off |
| `404` | `unknownItem` | No such item |
| `409` | `wrongArea` | The item is not a gift |
| `403` | `adminOnly` | An admin's gift, for someone who is not an admin |
| `404` | `unknownPerson` | The server knows nothing of `to` |
| `409` | `selfGift` | `to` is the caller |
| `409` | `notHere` | `to` is not at their desk now |
| `409` | `alreadySent` | The caller has a gift under way to `to` already |
| `409` | `deskFull` | Three gifts are under way to `to` already |
| `429` | `tooFast` | The caller sent three gifts in the last ten minutes |
| `429` | `giftLimit` | The caller sent fifteen gifts in the last 24 hours |
| `409` | `notEnough` | The caller's balance is below the price |

A refused gift takes nothing and brings nothing. A server older than gifts answers `404` with no `code`.

### `POST /v1/music/coin` and `POST /v1/music/play`

`{ "protocol": 1, "user": "bkader", "install": "…" }` to `/v1/music/coin` sells the caller one coin of the
music box for their tokens; `{ "protocol": 1, "user": "bkader", "install": "…", "song": "take.on.me" }` to
`/v1/music/play` puts a song of the box on for one coin. Both answer
`200 { "protocol": 1, "shop": { … }, "music": { … } }`, the caller's shop and the music box after it, as in a
presence answer.

The songs come with the server (`songs.json`: the coin's price and per song `id`, `title`, `artist`, `video`
and `seconds`) until the admin keeps a list of their own (see [The songs of the box](#the-songs-of-the-box)).
A song starts three seconds after it is put on, or three seconds after the last one
waiting ends, so every client has its player open in time. A coin waits in the wallet until it is used, and
what it cost is spent like any other purchase. The songs put on are kept in `office.json` (`plays`), so a
restart changes nothing.

| Status | Code | When |
|------|------|------|
| `403` | `unknownInstall`, `banned`, `muted` | As for the chat: a muted person can neither buy a coin nor put a song on |
| `403` | `musicOff` | The admin has turned the music box off |
| `404` | `unknownSong` | The box has no such song |
| `409` | `notEnough` | A coin: the caller's balance is below its price |
| `409` | `tooMany` | A coin: the caller cannot hold more |
| `409` | `noCoin` | A song: the caller has no coin |
| `409` | `songWaiting` | A song: it plays or waits already |
| `409` | `musicFull` | A song: six songs play or wait already |
| `409` | `tooManySongs` | A song: two of the caller's play or wait already |

A refusal takes nothing. A server older than the music box answers `404` with no `code`.

A coin is also what a game of foosball takes: it is sold while the box or the foosball table is on, and
`musicOff` answers only once both are off.

### Foosball: `/v1/foosball/…`

The server knows no rules of the game: the app of the one who started a match (`by`) works out the ball, and
the server carries the numbers from one player's app to the other's. Every request is a `POST` with `protocol`,
`user` and `install`; all but `frame` answer `200 { "protocol": 1, "shop": { … }, "foosball": { … }, "match": { … } }`.

| Path | Fields | What it does |
|------|------|------|
| `/v1/foosball/start` | `table`, `to`? | Without `to` a match against the computer, which takes the caller's coin and starts at once. With it an invitation that waits a minute; it takes nothing yet, but the caller must have a coin |
| `/v1/foosball/accept` | `match` | The one invited says yes: the coin of the one who invited is played and the match starts |
| `/v1/foosball/leave` | `match` | Declines an invitation, takes one's own back, or leaves a match, which the other then wins |
| `/v1/foosball/frame` | `match`, `after`?, `frame`?, `score`?, `over`? | A player's newest numbers there, the other side's back |

`frame` is a list of at most 48 finite numbers that the server does not read (`foosball/sim.ts` in the webview
writes and reads them). The answer is `{ "protocol": 1, "match": { … }, "seq": 812, "frame": [ … ] }`: the newest
frame of the other side, with its number `seq`; `frame` is left out when `seq` is the `after` the caller gave,
so nothing is sent twice. Anyone in the office may ask, without a frame of their own, and gets the frames of
the one who runs the match. `score` and `over` count only from that one. A match that is over (`stage` `over`,
`end` `played`, `left`, `declined`, `cancelled` or `expired`, `winner` when someone won) is still answered for
20 seconds, then it is `unknownMatch`.

A player whose app says nothing for 15 seconds has left (30 seconds for the first word), and no match lasts
longer than 20 minutes. A win counts for the week's list only over a person, and only when both apps had said
something. Matches and invitations live in memory: a restart ends them, and a coin that was played is gone.

| Status | Code | When |
|------|------|------|
| `403` | `unknownInstall`, `banned`, `muted` | As for the chat |
| `403` | `foosballOff` | The admin has closed the table |
| `404` | `noTable` | No foosball table with this id stands in the office |
| `404` | `unknownPerson` | `to` is nobody the server knows |
| `404` | `unknownMatch` | No such match, or not one the caller can answer or leave |
| `409` | `noCoin` | The caller, or the one who invited, has no coin |
| `409` | `tableBusy`, `playing`, `theyPlay` | The table, the caller or the other person has a match or an invitation already |
| `409` | `notHere`, `selfMatch` | The other person's app is closed, or they are the caller |
| `429` | `tooFast` | More than five invitations in two minutes |

### `POST /v1/snowman`

`{ "protocol": 1, "user": "bkader", "install": "…", "action": "roll", "x": 3.12, "z": 0.84, "r": 0.3 }`
→ `200 { "protocol": 1, "snowmen": [ … ] }`, every snowman as a presence answer has them. While the room
is dressed for the New Year, people build snowmen on the desks' floor together; anyone may move, stack or
dress anyone's. `action` is one of:

- `roll` with `x`, `z` and `r`: a new snowman of one ball of radius `r`, rolled at `x`, `z`; the caller is
  its `by`. With `onto` as well, the ball goes on snowman `onto` instead, as `stack` would put it, in one
  request (`tooTall`, `unknownSnowman`). The office holds 40 snowmen at most: a roll past that melts the snowman of one ball with
  nothing on it that has stood unchanged the longest, and when every one has been stacked or dressed it
  is `snowFull`.
- `move` with `id`, `x` and `z`: the snowman stands at `x`, `z` now; its balls keep the places they were
  rolled at.
- `stack` with `id` and `onto`: the balls of `id` go on snowman `onto`, the largest at the bottom (of two
  the same size, the one that was there first), each keeping where it was rolled; it wears what either
  wore, keeps the place and the `by` of `onto`, and `id` is gone. More than three balls in all is
  `tooTall`; `id` equal to `onto` is `400`.
- `decorate` with `id`, `part` (`eyes`, `nose`, `scarf` or `hat`) and `on`: puts the part on, or with
  `on` false takes it off.
- `plow`: sends the snow plough out for everyone, in apps from before the garden. `plowBusy` within five
  minutes of the last time.

The answer has the presence answer's `plow` beside `snowmen`.

`x` is from 0 to 40 and `z` from 0 to 240, in the frame of a thing placed with `"floor": "office"`, and `r`
from 0.06 to 0.32, all finite numbers; `id` and `onto` positive integers; `on` true or false. The server
rounds a place to the centimetre and a radius to the millimetre. Anything else is `400`, as is an `action`
it does not know; a field the action does not use is ignored, as are fields it does not know. `at` changes
only when something did.

| Answer | `code` | When |
|------|------|------|
| `403` | `unknownInstall`, `banned` | As for the shop. Someone the admin muted may still build |
| `409` | `noSnow` | The room is not dressed for the New Year; every snowman has melted |
| `429` | `tooFast` | The caller made 30 snowman requests in the last minute, or, for a roll, rolled 12 snowballs in the last ten minutes |
| `404` | `unknownSnowman` | No snowman has `id` (or `onto`) |
| `409` | `tooTall` | The stack would have more than three balls |
| `409` | `snowFull` | As above |
| `409` | `plowBusy` | As above |

The checks come in that order, and a refused request counts against no limit. Snowmen are kept in memory
only and never written to the data file, so they cost nothing to save; everyone sees a change at once
(`room`, see `POST /v1/chat/wait`). A server older than snowmen answers `404` with no `code`.

### `POST /v1/board`

`{ "protocol": 1, "user": "bkader", "install": "…", "action": "write", "board": 12, "text": "…", "pen": "blue" }`
→ `200 { "protocol": 1, "board": { … } }`, the whiteboards as a presence answer has them. `action` is one of:

- `write` with `board` (the number of a whiteboard that stands in the office), `side` (`front` when absent, or
  `back`), `text` and `pen` (`black` when absent, `blue`, `red` or `green`): a note of 1 to 80 characters on one line. Control, invisible and
  direction-changing characters are taken out and runs of blanks made one, as in the chat.
- `erase` with `id`: wipes a note off. Its writer may, and whoever bought the whiteboard, and an admin of the
  office, whose doing it goes to the person's list of acts; anyone else gets `notYours`.
- `report` with `id`: the caller no longer sees the note. Reported by two people, nobody does, until the
  admin keeps it or removes it. Reporting it again, or one's own, does nothing.

What keeps it kind: a note is always shown with its writer's name; one person writes at most one note in ten
seconds, ten an hour and three on one whiteboard, its two faces together, and reports at most ten an hour (`tooFast`, `tooManyNotes`);
someone the admin muted does not write (`muted`), and the notes of someone closed out are not shown; a note
with a word of the server's list or the admin's own is refused (`badWords`), compared word by word from its
beginning, so an ordinary word that only contains one is fine, also when its letters are set apart, stretched
or written with signs; and the words of a hidden note cannot be written again. Notes wipe themselves after
seven days. They belong to their whiteboard: carried it takes them along, put away they wait with it, and they
go when it is gone. A server older than this answers `404` with no `code`.

### `POST /v1/organization`

`{ "protocol": 1, "user": "bkader", "install": "…" }` →
`200 { "protocol": 1, "version": "<32 hex digits>", "organization": { … } }`: the settings of the organization as
its admin uploaded them, for an install that is in the office (`403` for one it does not know or a person closed
out). Every key is always there, empty when it was not given: `gateway`, `model`, `sideModel`, `modelWindow`
(tokens, `0` for none), `chatCompletionsImageModels`, `jiraUrl`, `bitbucketUrl`, `confluenceUrl`, `bugReportTo`,
`agentProjects`, `agentMarkers` and `agents` (`name` and `text`, the whole Markdown file). They are the values of
an organization build (AGENTS.md "Organization builds") without the office's own address. `version` follows from
them alone, so the same settings uploaded again are asked for by nobody.

There is no key, token or password among them, and the server takes none: a line of the uploaded file it does not
know is named to the admin and not kept.

### `POST /v1/leave`

`{ "protocol": 1, "user": "bkader", "install": "…" }` → `200 { "protocol": 1 }`. Forgets the install's
presence and totals.

### `GET /v1/health`

`200 { "protocol": 1, "ok": true, "version": "<server version>" }`.

### Admin

The admin pages are the server's own, in Turkish, plain HTML forms without a script. They are for whoever
runs the office: the room with names, everything of every person, and a way to step in.

| Route | What |
|------|------|
| `GET /` | The office at a glance: everyone with their state, app version, today's tokens (what counted, and what they reported), balance, things, how the admin set them apart and what looks off about them; the three periods of the leaderboard unmasked; the last acts of the admin |
| `GET /admin.json` | The same as JSON |
| `GET /admin/person?id=<id>` | One person: their installs, the last days hour by hour (the hours of the server's clock in which their tokens grew), per day what they reported and what counted, their things, their desk, their look, what they put in the office, and every form below |
| `GET /admin/settings` | The season, the visitor, the gifts and the music box, how many snowmen stand now, the rules of fair play and the admin password |
| `GET` `POST /admin/login`, `POST /admin/logout` | The login form and the way out |
| `POST /admin/act` | One act on one person (below) |
| `POST /admin/rules` | The daily ceiling, the oldest app that counts, and whether what is spent at a computer nobody is at counts (`dailyCap`, `minApp`, `countsUnattended` `1` for a ticked box) |
| `POST /admin/scene` | The season (`theme`: `auto`, `off` or `newyear`) and the visitor (`visitor`: the name, empty for none; `day`: the ISO weekdays, `1` Monday to `7` Sunday, one field each; `from` and `until`: whole hours 0 to 24 of the server's clock, `from` before `until`; `talkMinutes`: once in how many minutes they say something, 0 to 240, what is set when it is missing), and whether people may send each other gifts (`gifts` `1` for a ticked box) whether there is a music box (`music`, the same) and whether everyone may carry the office's things (`carry`, the same) |
| `GET /admin/music` | The songs of the music box, a form that adds one, and what plays and waits. `link`, `title`, `artist` and `length` in the query fill the form (**Düzenle**, or a song that was refused) |
| `POST /admin/music/song` | Adds a song, or changes the one of the same video: `link` (a YouTube address or a video's id), `title`, `artist` (1 to 80 characters each) and `length` (`3:45`, from `0:10` to `30:00`) |
| `POST /admin/music/remove` | Takes a song out of the box (`song`: its id) |
| `POST /admin/music/reset` | Puts the list that came with the server back |
| `GET /admin/campaigns` | The campaigns with how each stands, what was spent and given in it, and a form for a new one. `edit=<id>` fills the form with a campaign, `template=newyear` with one ready for New Year |
| `POST /admin/campaigns` | Saves a campaign: `id` (absent for a new one), `name`, `on` (`1` for a ticked box), `when` (`always` or `newyear`), `from`, `until`, `percent`, `group` and `item` (one field each), `free0` to `free2` and `at0` to `at2`. A form that cannot be saved is answered `400` with the page and what was typed still in it |
| `POST /admin/campaigns/switch`, `POST /admin/campaigns/remove` | Turns a campaign on or off (`id`, `on`), or deletes it (`id`) |
| `GET /admin/foosball` | The foosball table: whether people may play, who gets a share of the coins and how much, and what it has brought so far |
| `POST /admin/foosball` | Saves these |
| `GET /admin/board` | The whiteboards (**Beyaz tahta**): whether people may write, the admin's own words that do not go on them, and every note with who wrote it, when and who reported it, the reported ones first |
| `POST /admin/board` | `do` is `rules` (`on`, and `words`, one a line, at most 300), `remove` or `keep` with the note's `id` (keeping clears its reports, so everyone sees it again), or `wipe` for every note |
| `POST /admin/snow/clear` | Melts every snowman at once (**Kardan adamları erit**, beside their count on the settings page), with a line in the log when any melted |
| `GET /admin/organization` | The organization's settings (**Kurum ayarları**): what is there now, an upload and a form for each value |
| `POST /admin/organization` | `do` is `upload` (`multipart/form-data`: `organization.env`, which replaces every value, and `.md` files, each adding or replacing the agent of its name; 512 KiB together), `save` (the form's values), `remove-agent` (`agent`: its name) or `wipe` |
| `POST /admin/password` | A new admin password, with the current one |

**Who gets in.** With an admin password set, only a browser that logged in with it, from anywhere. Without
one, only a request from the server machine itself (a loopback peer) whose `Host` names that machine
(`localhost` or a loopback address, so a web page elsewhere cannot reach it through a name it points
there). A server behind a reverse proxy on the same machine sees every request as loopback, so such a
server must set a password.

**The login.** `POST /admin/login` takes the password from the form. A right one opens a session: a random
token in the cookie `aib_office_admin` (`HttpOnly`, `SameSite=Strict`, `Path=/`), of which the server keeps
only a SHA-256, in memory; it lasts 12 hours from its last use, and a restart of the server ends every
session. A wrong one is `401`; after five wrong passwords in ten minutes an address waits (`429` with
`Retry-After`), and after thirty from anywhere everyone waits a minute. Every form carries a token of its
session, and a `POST` without it is refused, so another site cannot act with the admin's browser. Every
page is sent with a content security policy that allows no script and no frame, and `no-store`.

**The password.** Never kept as it is: the server keeps a PBKDF2-HMAC-SHA256 hash with 600,000 rounds and a
random 16-byte salt, as one line, `$pbkdf2-sha256$i=<rounds>$<salt>$<hash>` (base64 without padding), and
compares in constant time. `--admin-password-file` may name a file that holds the password itself: at
start the server replaces the file's content with that line, so the password stands in it only until the
first start (when the file cannot be written, the server says so in its log and goes on with the hash in
memory). `AI_BRIDGE_OFFICE_ADMIN_PASSWORD` may hold either. `POST /admin/password` asks for the current
password, takes a new one of at least 8 characters, writes its hash into the file, ends every session
and opens a new one for the browser that changed it; a server whose password came from the environment
cannot change it from the page. **A forgotten password**: write a new one into the file and restart the
server.

**What the admin can do to a person** (`POST /admin/act`, each one a form on the person's page, each one
a line in the log):

| Act | What it does |
|------|------|
| Give tokens, take tokens | Adds to or takes from what the person has to spend (`granted`, `taken`), the tokens that came with gifts included; never part of the leaderboard |
| Count the days again | Counts every kept day again by the ceiling in force now: what a day reported above it stops counting |
| Strike a day out, or every day; count a day again | Nothing of a struck-out day counts, whatever comes later, for the wallet and for the leaderboard. Counting it again takes it up to the ceiling |
| Stop earning | Nothing the person spends counts until it is started again (`frozen`) |
| Hide from the leaderboard | Left out of every period (`hidden`) |
| Mute | Cannot say anything in the chat (`muted`) |
| Close the office | Not let in at all: every request is `banned`, and they are gone from the room (`banned`). Works on an id the server has never seen, too |
| Make an admin, or no longer one | An admin's shop lists the admin's things, their figure may wear the crown and the cape |
| Note | The admin's own words about the person, shown on the admin pages only |
| Give a thing, take a thing | Any thing of the shop for nothing, and the ones that are only given; a desk's thing they own already is given as one more copy, up to nine of it in all. Taking one takes every copy of it and takes it off every slot of the desk that holds it, its own and the copy slots (whose places are forgotten), with or without the tokens back: the price once for each one taken |
| Clear the desk, reset the figure | Everything off the desk and back in its standard place; the look forgotten and the clothes taken off (both stay theirs) |
| Take a thing out of the office | One of the things they placed in the lounge, with or without the tokens back |
| Empty the wallet | Tokens, the tokens that came with gifts, what was spent and every thing |
| Delete a computer | Forgets one of their computers, as if it had left (`forgetInstall`, `install`): its last visit, version and totals. Their tokens, things and seat stay, and what was credited is not credited again. A computer still in the office is back at its next presence; without any computer the person is out of the room and the leaderboard until one comes |
| Forget the person | Everything the server keeps of them. They come back as a newcomer at their next presence |

Being an admin is a fact of the server (`admins` in `office.json`), set here and nowhere else: the first
admin is made by whoever can open the admin pages, on their own person's page. An admin in the room has
no power there: every act goes through these pages and their password.

#### The songs of the box

The box has the songs that came with the server until the admin changes one; from then on the list is the
admin's own, kept whole in `office.json` as `songs`, and an update of the server leaves it alone. **Standart
listeye dön** drops it. It holds at most 100 songs, since every presence answer carries the list, and a file
edited by hand is read without what is not a song an app can play. The server cannot look anything up on
YouTube, so the admin types the name and the length; a song a label allows only on YouTube itself shows only
when an app plays it. The id of an added song is `yt.` and the video's id in hex, so the same video always has
the same id.

A song taken out while it plays stops at every app's next presence and its coin is spent; one that waits gives
its coin back, and the ones behind it come forward. A changed length holds for the next time it is put on.

#### Campaigns

A campaign (`campaigns.rs`, kept in `office.json` as `campaigns`, at most 20) takes something off prices,
gives something away, or both.

- **When it runs.** While it is on, between its first and last day on the server's calendar (either may be
  empty, both are included), and with `when` `newyear` only while the room is dressed for New Year. So a New
  Year campaign starts and ends with the theme by itself, or with the theme the admin turns on by hand.
- **The discount.** 0 to 90 percent off what it covers: everything, the New Year things, the desk's things,
  clothes, the office's things, gifts, the music box's coin, or single items. Discounts never add up: of
  several campaigns the best one counts, on top of `--price-percent`, and nothing costs less than one token.
  Whoever a gift is for gets half of what was paid for it, not of the full price, and the foosball table's share
  is a part of what a coin costs at the time it is played.
- **The freebies.** Up to three things or coins, each once a person and never an admin's own thing or a gift.
  One at 0 tokens comes with the next presence of everyone in the office; the others once the person has spent
  that much in the shop while the campaign ran, whatever they bought. A desk's thing and clothes go on by
  themselves where the slot is free, one the person has already comes as one more copy (clothes do not), and a
  thing for the office waits put away until they place it. While someone has as many things for the office as
  one may have, it waits until there is room.
- **Afterwards.** Prices go back; what was bought or given stays. Changing a campaign keeps what it knows of
  who spent and got what; deleting it forgets that. **Empty the wallet** sets a person's spending in every
  campaign to 0 but gives them no freebie twice; **Forget the person** forgets both. Taking a thing back
  *with* the tokens returns its full price, also when it was bought cheaper.

**The season, the visitor, the gifts, the music box and carrying** are kept in `office.json` as `scene`:
`{ "theme": "auto", "visitor": { "name": "Hoca", "days": [2, 4], "from": 9, "until": 18, "talkMinutes": 10 }, "gifts": true, "music": true, "carry": true }`,
the defaults while nothing was saved (a `scene` without `gifts`, `music` or `carry` means on). With carrying off
only the one who bought a thing moves it. With gifts off nobody can send
one and the presence answer has no `gifts`, so the robot and its dock are gone from the room. With the music box off the
presence answer has no `music`, the box is gone from the room, the song that plays stops everywhere at the
next presence, and who put on a song that had not started has their coin back. `auto` dresses the room for New Year from 15 December to 6 January of
the server's calendar, `off` never, `newyear` always. The visitor comes on the listed days between the
hours, on the server's clock; an empty name means no visitor. The name is shown over the visitor's figure
to everyone: write the name the office knows them by. `talkMinutes` (0 to 240) is once in how many minutes
the visitor says something: 0 never, 1 at every desk they stop at, 10 while nothing was saved. A file edited
by hand is read leniently (an unknown theme is `auto`, impossible hours mean no visitor).

**The foosball table** is kept in `office.json` as `foosball`:
`{ "rules": { "on": true, "share": 25, "keeper": "adeniz" }, "shared": 1500000, "results": [ … ] }`. For every coin
played, `share` percent of its price goes to the wallet of `keeper` at once, as `received` like a gift's half:
to spend, never usage. An empty `keeper`, the default, means nobody gets one, and the keeper's own coins bring
them nothing. `shared` is what it has brought in all, `results` the wins of the last week.

**What looks off.** The pages mark a person whose tokens of the last 7 days were not all counted
(`held`), one of whose days grew in 16 or more different hours of the clock (`allDay`), and one whose app
is older than the office asks for (`oldApp`). A mark decides nothing; the admin does.

## The desk shop

Tokens are a currency of the office server alone: they are not money, not the provider's bill, and no
other server, client or file knows them.

- **What goes in.** The server credits a person's wallet from the usage their presences carry: per day,
  the sum of every install's input and output tokens for that day. A day is credited only by what it grew
  since it was last credited, so a repeated presence, a second computer, leaving and coming back, or a new
  install id never counts a token twice. Only the last 31 days (`creditDays`) are credited; older usage a
  client sends counts for nothing. The credit records of a day are kept for 62 days and then dropped.
- **What stays.** A wallet is the person's, not an install's: `leave` forgets the install's presence and
  totals, never the wallet, its items or the desk. Coming back credits only what grew after the last
  credit.
- **What it costs.** The items and their prices in tokens are compiled into the server
  (`ai-bridge-office-server/src/catalog.json`): ten slots (monitor, keyboard, mouse, mouse pad, lamp, plant,
  drink, sound, ornament, gadget) and seventy-four items, from a 2-million-token coffee to a 150-million-token row
  of three monitors, chosen for someone whose built-in agent uses about 10 million tokens on a busy day.
  `--price-percent` scales every price (100 means as listed; 50 halves them, 200 doubles them; 1 to 10000,
  never below one token). An item owned is the person's for good. A desk's thing may be owned more than
  once, up to nine of the very same item, each bought at its price: the first is in `owned`, the others
  are its `copies`, and each can stand in a slot of its own (its own slot and the copy slots `lamp.2` to
  `lamp.9`), so a desk can hold two lamps or three plants. Clothes are owned once.
- **Clothes.** Sixty-four items to wear (`"area": "wear"`) in five slots: tops (a striped sailor shirt, a polo
  shirt, a linen shirt, a lumberjack shirt, a roll-neck, an argyle slipover, a track top, a varsity jacket, a bomber
  jacket, a pea coat, a waistcoat with shirt and tie, a blazer, a dress shirt, a hoodie,
  a Hawaiian shirt, a raincoat, a Christmas sweater, a reindeer sweater, a denim jacket, a leather jacket, the Türkiye national jersey, the Fenerbahçe,
  Galatasaray and Beşiktaş jerseys, a suit and tie, a tuxedo; 40 to 400 million tokens) and, in the same slot,
  dresses (a floral sundress, a polka dot dress, a little black dress, a sequin party dress, an evening gown;
  90 to 280 million), trousers (shorts, jeans, joggers, chinos, cargo, plaid, suit; 40 to 120 million), skirts (denim, pleated, plaid, tulle, leopard, leather; 45 to 95 million), scarves (wool,
  candy cane, rainbow, Türkiye, Fenerbahçe, Galatasaray, Beşiktaş; 30 to 90 million) and hats (a cap, a watch cap,
  a bucket hat, a flat cap, a captain's hat, an elf
  hat, reindeer antlers, a beret, a chef's hat, a fedora, a graduation cap, a cowboy hat, a top hat; 35 to 300
  million). They are dearer than the desk's things on purpose: a club's
  jersey is 180 million tokens. `covers` names the slots a piece takes the place of: trousers a skirt's, a dress
  both, so putting one on takes the other off.
- **An admin's own things.** Four more items carry `"only": "admin"` and cost nothing: a golden name plate
  that says ADMIN (`deco.nameplate`), a ban hammer on a stand (`gadget.banhammer`) and a jewelled goblet
  (`drink.goblet`) for the desk, and a server rack with a crown on it (`fun.serverrack`) for the lounge.
  Only an admin's shop lists them, and the server refuses them to anyone else (`adminOnly`), on the desk
  and in the lounge of someone who is no longer an admin too.
- **Things that are only given.** A small bottle of rakı with a glass of it and one of water (`drink.raki`),
  a small bottle of red wine with a poured glass (`drink.wine`) and a small bottle of beer with a Viking's
  drinking horn full of it on a stand (`drink.vikingbeer`) carry `"only": "given"`: nobody can buy them
  (`notForSale`), an admin neither. The office's admin gives them to anyone with **Eşya ver** on the person's
  page, or as a freebie of a campaign, and takes them back there. Whoever has one finds it under **My things**,
  not in the shop. An app from before them draws the plain mug.
- **What counts.** Not every token a client reports: see [Fair play](#fair-play).
- **Older servers.** A server older than the shop sends no `shop` and the page shows no shop; one older
  than looks sends no `look` and the page offers no figure editor; one older than arranging sends no
  `arrangement` and the Shop tab offers no **Arrange my desk**. A server started again from an older
  binary reads the same `office.json` but drops the wallets, looks, arrangements and seats it does not
  know, and the next save writes the file without them: do not go back to an older server after people
  have bought things, chosen a look or arranged their desk. One older than seats sends no `seat`, and the
  app seats everyone in the order of their ids, so a newcomer can move others. One older than the office's
  things sends no `roomItems`, and the Office side of the shop says so; one older than interactions answers
  `/v1/interact` with 404, and a click in the room says the server cannot show that yet.

## Fair play

The office believes what an app says about its tokens, and an app can be made to say anything: no rule
here is a proof. What stands against cheating is that the easy ways are closed, a day has a ceiling, and
the admin sees what looks off and decides the rest by hand.

**In the app** (`ai-bridge-core/src/office/usage.rs`), before anything is sent:

- **A schedule's turns do not count.** A turn the scheduler started (a scheduled message, a task of the
  Scheduled tasks page), the goal such a turn set and the tasks it delegated add nothing to the day's
  totals. A message the person writes in that chat counts again, with the goal it sets.
- **A computer nobody is at does not count.** While the computer has gone unused for 30 minutes (Windows'
  idle time; where it cannot be read, someone is there), what the agent spends adds nothing. A long task
  the person started counts for its first half hour without them.
- The console command `aib` never counted: only the app keeps the book.

What does not count is not added later either, and none of it is sent as such: the totals are just smaller.

**On the server** (`ai-bridge-office-server/src/moderation.rs`), for every app, an older one included:

- **A day's ceiling** (`rules.dailyCap`, 30 million tokens until the admin sets another, or none): of one
  person's day, across all their computers, only that much counts. The wallet and the leaderboard are both
  made of what counted (`counted`), never of what was reported (`credited`). What a day reported above the
  ceiling never comes in later.
- **The oldest app that counts** (`rules.minApp`, none at first): tokens of an app older than it, or of
  one that does not say its version, do not count, and the shop tells that person to update. Set it to the
  first version that has the app's own rules once the office has updated, so that nobody stays on an older
  app to get around them.
- **Whether a computer nobody is at counts** (`rules.countsUnattended`, `false` at first): the rule itself
  is the app's, which is the only one that knows whether someone is there. The admin's switch on the rules
  page reaches every app as `fairPlay.countsUnattended` in its next answer; from then on that app counts
  what it spends with nobody there, and leaves it out again from the round after an answer without it.
  What was left out before is not added. A schedule's turns are left out either way.
- **The admin's hand**: stopping a person's earning, striking days out, counting days again by a new
  ceiling, taking tokens and things, hiding someone from the leaderboard, closing the office to them
  ([Admin](#admin)).
- **Hours.** For today and yesterday the server notes in which hours of its clock a person's tokens grew
  (`hours`, 24 bits a day). It changes nothing by itself: the person's page shows it, and a day that grew
  in 16 hours or more is marked.

The shop shows each person their own side of it: how much of today counted of the ceiling, and a sentence
when the ceiling is reached, the admin stopped their earning, or their app is too old.

## Chat

A line someone types shows as a speech bubble over their figure, for everyone in the room, and goes into
the list of recent lines on the Office page. The server and the app keep the lines of the last half hour in
memory, never on disk.

- **On the server.** Chat lives in memory only (`ai-bridge-office-server/src/chat.rs`): never in
  `office.json`, and its text never in a log. It keeps the newest 300 lines and none older than half an
  hour, so a client between two waits misses nothing and one that comes back (`recent`) finds what was
  said meanwhile; interactions share the log but stay two minutes (the newest 100), and never push a line
  out. A restart forgets them all. Five lines per person in ten seconds at most. A wait holds one of the
  server's 1024 connections for up to 25 seconds and the server holds at most 256 at once, plenty for an
  office of a few dozen people with one app each. Hyper's header timeout covers only reading a request's
  head and the body timeout only its body, so neither cuts a held wait.
- **In the app.** The core (`ai-bridge-core/src/office/chat.rs`) runs one loop for the whole app, from the
  start of the office's own loop to the app's end, that asks `/v1/chat/wait` again as soon as it answers
  while the office is on and connected and has an address, whether or not a window shows the Office page.
  Its first wait at a server asks for `recent`, and those lines go to every window as `OFFICE_CHAT` with
  `recent: true`: history for the list, never bubbles. Each later answer that has entries goes to every
  window as `OFFICE_CHAT`, exactly as the server sent them. A failure waits 2 seconds, then 4, 8 and 16,
  at most 30; a server without chat is asked again after a minute. When the office moves to another server
  or is turned off, what was heard is forgotten, and the loop starts again from what that server keeps.
- **History.** The core keeps the newest 300 lines it heard (never an interaction), each as the server
  sent it, in memory only, and answers them with `GET_OFFICE_CHAT`; the user's own line goes in as soon as
  the server accepts it. The page reads them when it opens and when the office's address changes.
- **Unread and mentions.** While no window holds a lease, a line someone else says is unread: the view's
  `chatUnread` counts it and the rail's Office row shows the count. A lease that starts or is renewed marks
  every line read. A line that tags the user, that is, has `@` followed by the user's login, display name
  or the first word of it (case and the Turkish i's aside, no letter or digit right after, and no longer
  name of someone else there: `@Can Ak` is not every Can), counts apart in `chatMentions`: as `@2` on the
  rail's Office row and on the chat bar, and as a number on the app's icon in the taskbar
  (`Host::show_badge`). It counts until a window that has the focus shows the recent lines, or until the
  user says something. While no window with the Office page has the focus it is also an OS notification
  (`Host::show_notification`, "@ Can sizi ofiste etiketledi" with the line, in English when the app is in
  English); an ordinary line never is one. The lines the server kept from before are history: never
  unread, never a mention, never a notification.
- **Emoji.** The face beside Send opens the picker (`EmojiPicker`, the list in `emojis.ts`, without flags, which
  Windows draws as two letters); the last sixteen picked are kept on this computer (`localStorage`
  `aibridge:officeEmoji`). A line of a few emoji alone is drawn larger in its bubble and in the recent lines. To
  the server it is text like any other.
- **Tagging.** An `@` in the chat bar offers the people of the office as they are typed, by the start of
  the name, of a word of it or of the login; the arrows choose, Enter, Tab or a click puts the whole name
  in, Escape closes the list. The recent lines mark each tag, and a line that tags the user stands out
  (`mentions.ts`, which follows the core's rule).
- **Leases.** An open Office page sends `WATCH_OFFICE_CHAT { watching: true, focused, historyOpen }` when it
  opens, every 20 seconds while it is in view and when its window gets or loses the focus or its recent
  lines open or close, and `{ watching: false }` when it is hidden or closed. A lease lapses 45
  seconds after its last renewal, so a window that died stops counting as one in view. Leases are per
  connection, so a paired device holds its own. A lease no longer starts or stops the loop.

## The server

```
ai-bridge-office-server [--listen 0.0.0.0:7420] [--data ./office-data] [--admin-password-file <file>] [--price-percent 100]
```

`AI_BRIDGE_OFFICE_LISTEN`, `AI_BRIDGE_OFFICE_DATA`, `AI_BRIDGE_OFFICE_ADMIN_PASSWORD` and
`AI_BRIDGE_OFFICE_PRICE_PERCENT` do the same. It
needs no root: a user-level process on a port above 1024. Its data is one JSON file, `office.json` in the
data folder (`wallets` among it: per person `earned`, `spent`, the `credited` days, `owned` and
`equipped`, and for fair play `counted` (per day, what counted of `credited`), `hours`, the `voided` days,
`granted` and `taken`; `rules`: `dailyCap`, `minApp` and `countsUnattended`; `standings`: per person the admin set apart
`frozen`, `hidden`, `muted`, `banned` and `note`; `admins`: the ids of the office's admins; `log`: the
admin's last 300 acts, each `at`, `target` and `what`; `looks`: per person their choices; `arrangements`: per person, per slot its place `x`,
`z`, `turn`; `seats`: per person their seat; `roomItems`: the things bought for the office, each `id`,
`item`, `owner` and `place`, and `nextRoomItem`, the number the next one gets; `bowls`: when each of the
cats' bowls was filled last, `at`, and `by` whom; a file without `looks`,
`arrangements` or `roomItems` reads as none,
and one without `seats` seats everyone listed at start in the order of their ids, as clients drew the room
before; one from before fair play reads every credited day as counted in full, until the admin counts the
days again), written atomically at most every few seconds and at shutdown. A file it cannot read stops the
start with the reason (it never starts empty over it). Days are the server machine's local calendar.

The leaderboard snapshot is made when the server's date changes (checked every minute) and at start when
it is missing or old.

Build for a Linux server: `bash ./scripts/build.sh office-server-build` (a static musl binary, built in
Docker with Rust 1.88, written to `desktop/target/office-server-linux/`). For a local try:
`bash ./scripts/build.sh office-server-dev -- --listen 127.0.0.1:7420`. `--version` prints the version.

## Installing the server

Whoever runs the office installs it as an ordinary user of an x86-64 Linux machine, with no root:

```
curl -fsSL https://github.com/Birkankader/ai-bridge-releases/releases/download/office-server/install-office-server.sh | bash
```

Options go after `bash -s --` (`... | bash -s -- --port 7500`); `--help` lists them. Running the same
command again updates the server; what was set once (`--port`/`--listen`, `--data`, `--price-percent`) is
kept in `office.env` and used again.

**What it makes.** Everything is in one folder the user owns, `~/ai-bridge-office` unless `--dir` says
otherwise (mode 700, files 600 where they hold something):

| Path | What |
|------|------|
| `bin/ai-bridge-office-server` | The program. An update keeps the one it replaced as `.previous` and a program that did not come up as `.failed` |
| `office.env` | `AI_BRIDGE_OFFICE_LISTEN`, `AI_BRIDGE_OFFICE_DATA` and, when set, `AI_BRIDGE_OFFICE_PRICE_PERCENT`, as `KEY=VALUE` lines without quotes. Other lines (`RUST_LOG=debug`) are kept and exported too |
| `admin-password` | The admin password: 36 hex digits from `/dev/urandom`, made at the first install and shown once, passed with `--admin-password-file`, so the admin pages open from anywhere after a login with it. The server replaces it with its salted hash at its first start, so the file holds no password after that. An update from a version that kept the password itself shows it one last time, and puts it back if the program from before has to run again |
| `data/office.json` | The office itself. The installer never writes it; `--data` points at the folder of a server that ran before, to keep its wallets, desks and looks |
| `office-server.sh` | `start`, `stop` (SIGTERM, so the server saves; killed after 30 s), `restart`, `status`, `log [lines]`, and `watchdog`. Written again at every install |
| `office-server.log`, `.log.1` | What the server writes; it starts again at a start when larger than 5 MiB |
| `office-server.pid`, `office-server.lock` | The server's process (trusted only while `/proc/<pid>/exe` is the program) and the folder that keeps an update and the watchdog apart |

Outside it: `~/.config/ai-bridge-office/location`, the folder (one user runs one office server, and a run
without `--dir` finds it), and two lines in the user's crontab, both ending in `# ai-bridge-office-server`:
`@reboot … start` and a `watchdog` every minute. The watchdog starts the server when it is not running and
restarts it when `/v1/health` did not answer twice, ten seconds apart; it skips a minute while an update
holds the lock. The server runs in a session of its own (`setsid`), so the end of the SSH login that
started it does not end it. Why crontab: `systemd --user` survives a logout only with lingering, which
needs an administrator.

**An install, step by step.** The checks come before anything is stopped:

1. Linux on x86-64, a version (the published installer names its own in `OFFICE_VERSION`; this
   repository's copy names none and needs `--version` or `--from`), a port from 1024 to 65535.
2. The program is downloaded beside the running one (`curl`, else `wget`) with its `.sha256`, checked, and
   run with `--version`, which must name the version. A program that cannot run says whether the folder's
   file system is `noexec` or SELinux refuses it. `--from <file>` takes a copy brought over by hand instead,
   checked against `<file>.sha256` when that is beside it; `--base-url` reads from a mirror of the same
   layout.
3. `office.env`, the password and `office-server.sh` are written.
4. Holding the lock: when another office server already answers on the port and this one did not start it
   (an earlier hand-made install), it stops, takes back what a first install wrote, and says to stop that
   one and run again with `--data`. Otherwise the running server is stopped, the program swapped, and the
   server started; it must answer `/v1/health` within 30 seconds, or the program it replaced is put back
   and started, and the run fails with the end of the log.
5. The crontab lines are written (`--no-autostart` removes them), with a warning when there is no
   `crontab`, it refuses the user, or no cron daemon seems to run. A crontab that cannot be read for
   another reason than that there is none is never written.

The health check asks `127.0.0.1` (`[::1]` for `[::]`) when the server listens on every address, else the
address it listens on, with the proxy variables left out, through `curl`, `wget` or bash's `/dev/tcp`.

`--uninstall` stops the server, removes the crontab lines, the program, the scripts and the settings, and
keeps the data and the password; with `--purge` it removes `office.json` and the password too.

A forgotten admin password: write a new one into `admin-password` and run `office-server.sh restart`; the
server hashes it at that start. It can also be changed on the admin pages, with the current one.

What it cannot do without an administrator: open the port in the firewall, give the machine a DNS name,
let the user use crontab, or run programs from a home folder that is `noexec`.

**Publishing it.** `bash ./scripts/build.sh office-server-release` prepares and `--publish` publishes, as
`release-desktop` does: the prepare run refuses on changes that are not committed, when that commit is not
on the public `main` of `Birkankader/ai-bridge-desktop` or its page needs an account, and when the releases
repository already has `office-server-v<ver>` or a newer one, then builds with `office-server-build`
(Docker), checks that the program is an x86-64 ELF of the version and that the checkout is still the same
commit, and writes into `dist/office-server-<ver>/`:
`ai-bridge-office-server-<ver>-linux-x64`, its `.sha256` (`sha256sum` format), `install-office-server.sh`
(the installer with `OFFICE_VERSION="<ver>"` written into its one empty line) and
`ai-bridge-office-server-<ver>-source.txt`, the AGPL corresponding source as a link to that commit and to its
download; the release's notes name it too. The publish
run checks the folder holds exactly those and that the commit is still public, makes release `office-server-v<ver>` a draft prerelease with
them, its tag to go on an empty commit of its own that it first adds to the releases repository's
default branch, downloads them back and compares them, publishes it with `--latest=false`, replaces
`install-office-server.sh` in the release tagged `office-server` (a published prerelease that holds only
it; the first publish makes it) and moves that tag to the same commit, and reads the installer's and the
program's addresses back. GitHub dates and lists a release by the commit its tag points at, not by when it
was published: while every tag was on the repository's first commit, every release had one date, releases
of one date are listed by version and a tag that is no version comes last, so the office server's two
releases were on the last page. A tag that cannot be moved leaves the installer replaced and says so. Every office
release is a prerelease because GitHub makes a new release that is not one Latest, and the app's update
feed is the `latest.json` of the release marked Latest: the run reads that feed before and after and fails
loudly if it stopped answering. The version is the workspace's, so a new office server needs a version
that has no `office-server-v<ver>` yet.

## The client in the app

- Files: `~/.ai-bridge/office.json` (`enabled`, absent means on; `url`, absent means the built-in
  address; `shareStatus`, `false` once the user keeps whether they are at the computer and their calendar to
  themselves, absent means on; `install`; `informedAt`) and `~/.ai-bridge/office-usage.json` (`schemaVersion` 1, `days`: per
  local date `input` and `output`, the newest 40 days). Both global, never read from a project.
- `office.json` that cannot be read means off with a notice in Settings, never rewritten until the user
  changes something. `office-usage.json` that cannot be read is kept as `office-usage.json.bad` and
  counting starts again.
- The organization's settings (`Office::take_organization`, after every presence): when the answer's
  `organization` is another version than the one in `~/.ai-bridge/organization.json`, the app asks for them, keeps
  the answer as it came and uses it at once (`organization::received`); `""` removes the file, no field at all (an
  older server) changes nothing, and a version that could not be taken is asked for again after five minutes. The
  build's own values come first and the user's before both. Then a provider profile without endpoint and key
  starts on the gateway, a `chatCompletionsImageModels` that is empty or was the server's becomes the new list, and
  `ORGANIZATION_CHANGED` tells every window to ask again for what it shows. The office is plain HTTP, so its answer
  is read with the app's own limits (an address must be one a user could save, a broken value is left out), and a
  saved Jira, Bitbucket or Confluence token is never sent to an address that came this way unless it was saved for
  that server (`tokenFor` in `atlassian.json`); the panel then asks for a token again. The gateway of a profile
  that has one is never moved. The view's `organizationAt` is when they came, shown under **Office server**.
- The built-in address is `office::BUILT_IN_URL`, the `AI_BRIDGE_ORG_OFFICE_URL` of an organization's build
  (AGENTS.md "Organization builds"). While it is empty and the user has set none, nothing is sent and the page
  says there is no server. The user's own address is in `office.json` on that computer only, so with no built-in
  one a person's new computer is not in the office until they type it there: the office then goes on showing
  their old computer, with its last visit and version.
- A computer that left (`/v1/leave`) is forgotten, but its days stay credited in the wallet. While the newest of
  them is newer than every day the person's other computers reported, the admin pages say so (`goneUntil`, worked
  out from the wallet when the page is drawn, `State::gone_until`): a tag beside the name, and on the person's page
  the day and why the last visit and the version are an older computer's. So does one the admin deleted. Nothing more is kept of the computer.
- Messages: `GET_OFFICE` and `UPDATE_OFFICE { enabled?, url?, shareStatus?, informed? }` answer the view
  (with `shareStatus`);
  `OFFICE_CHANGED` pushes it to every window when it changes. `BUY_OFFICE_ITEM { item }` and
  `EQUIP_OFFICE_ITEM { slot, item | null }` pass the choice on to the server and answer the view, with
  `refused` (the server's `code`) and `reason` when the server said no; they fail while the office is off or
  not connected. `UPDATE_OFFICE_LOOK { look | null }` does the same for the user's look (null or `{}` takes
  it away), and `ARRANGE_OFFICE_DESK { arrangement | null }` for where the things on the user's desk stand
  (null or `{}` puts them back in their standard places; `Office::arrange`). The view's `shop`, `look` and
  `arrangement` are the server's, as it sent them; `arrangement` is null until a server that keeps
  arrangements answers. The view's `clockOffset` is how far the server's clock is ahead of this computer's
  in milliseconds, measured at every presence (the answer's `now` against the middle of the request), null
  until a server answers; a change of it alone pushes nothing.
- The office's things: `BUY_OFFICE_ROOM_ITEM { item, place }` and `PLACE_OFFICE_ROOM_ITEM { id, place | null }`
  pass the choice on and answer the view, with `bought` (the new thing's number) after a purchase and
  `refused` and `reason` as the shop's. The view's `roomItems` is the server's list as it sent it, null
  until a server that keeps them answers. `SWITCH_OFFICE_ROOM_ITEM { id, on }` turns one on or off the same way
  (`noRoaming` when the server answered 404 with no code).
- Walking about: `ROAM_IN_OFFICE { tab, start?, pose?, end? }` passes one exchange on and answers what the server
  did (`now`, `roamers`, `carry`, `taken`), never the view, or `{ refused, reason }` (`noRoaming` when the server
  answered 404 with no code). It is asked some ten times a second while someone walks, so it changes nothing of the
  view and is not logged. The view's `roam` is the presence's.
- Interactions: `INTERACT_IN_OFFICE { kind, target }` answers `{ interaction }`, the interaction as the
  server keeps it, which also goes to every window in `OFFICE_CHAT`; or `{ refused, reason }` (`tooFast`,
  `unknownInstall`, and `noInteractions` when the server answered 404). `OFFICE_CHAT`'s `messages` hold
  the lines and the interactions as the server sent them; the page tells them apart by `text`.
- Gifts: `SEND_OFFICE_GIFT { to, item }` answers the view with `gift`, the server's gift as it sent it, or
  with `refused` and `reason` (the codes of `/v1/gift`, and `noGifts` when the server answered 404 with no
  code). The view's `gifts` is the server's list as it sent it, null while the server sends none; a gift's
  `tokens` and the wallet's `received` are absent from a server older than gifts that bring tokens, and the
  page reads them as 0.
- The music box: `BUY_OFFICE_COIN` (no fields) and `PLAY_OFFICE_SONG { song }` answer the view with the
  server's `shop` and `music` kept at once, or with `refused` and `reason` (the codes of `/v1/music/…`, and
  `noMusic` when the server answered 404 with no code). The view's `music` is the server's as it sent it,
  null while the server sends none.
- Foosball: `START_OFFICE_FOOSBALL { table, to? }`, `ACCEPT_OFFICE_FOOSBALL { match }` and
  `LEAVE_OFFICE_FOOSBALL { match }` answer the view with the server's `shop` and `foosball` kept at once and
  `match`, or with `refused` and `reason` (the codes of `/v1/foosball/…`, and `noFoosball` when the server
  answered 404 with no code). `EXCHANGE_OFFICE_FOOSBALL_FRAME { match, after?, frame?, score?, over? }` answers
  only what the server answered. The core tells of a new invitation with an OS notification unless an Office
  page has the focus.
- The whiteboard: `USE_OFFICE_BOARD { action, board?, side?, text?, pen?, id? }` checks only the shape of each field
  (`action` one of `write`, `erase`, `report`) and answers the view with the server's `board` kept at once, or
  with `refused` and `reason` (the codes of `/v1/board`, and `noBoards` when the server answered 404 with no
  code). The view's `board` is the presence answer's as it sent it, null while the server sends none. A
  paired device may send it.
- Snowmen: `BUILD_OFFICE_SNOWMAN { action, x?, z?, r?, id?, onto?, part?, on? }` checks only the shape of
  each field (`action` one of `roll`, `move`, `stack`, `decorate`; `x`, `z`, `r` finite numbers; `id`,
  `onto` positive whole numbers; `part` text; `on` true or false), passes the fields given on as they came
  (a null one as if absent) and answers the view with the server's `snowmen` kept at once, or with
  `refused` and `reason` (the codes of `/v1/snowman`, and `noSnowmen` when the server answered 404 with no
  code); it fails with an error for a field of the wrong shape and while the office is not connected. The
  view's `snowmen` is the presence answer's as it sent it, null while the server sends none (a
  room not dressed for the New Year, or a server from before them). A paired device may send it.
- Chat messages: `SEND_OFFICE_CHAT { text }` sends one line (checked as the server checks it) and answers
  `{ message }`, the message as the server keeps it, which also goes to every window as `OFFICE_CHAT`; or
  `{ refused, reason }` when the server said no (`tooFast`, `unknownInstall`, and `noChat` when the server
  answered 404); it fails while the office is not connected. `WATCH_OFFICE_CHAT { watching }` is the lease
  (no answer). `GET_OFFICE_CHAT` answers `{ messages }`, the lines heard at the server the office is on
  now (empty while it is off). `OFFICE_CHAT { messages, recent? }` pushes what was said; the same message
  can come twice (once when it is accepted, once from the wait), and the page shows it once by its `id`.
  The view's `chat` is `unknown` until the server is asked, then `available` or `unsupported`, and
  `chatUnread` is the count of unread lines. A paired device may send all three: none opens anything on
  the computer.
- Tokens are counted where the provider reports them (`native::provider`), so the built-in agent's chats,
  child tasks, titles, summaries and the app's own pull request reviews all count. Claude Code, OpenCode
  and DeepSeek chats do not, and neither does `aib`, which is another process.
- What the book leaves out ([Fair play](#fair-play), `office/usage.rs`). The scheduler marks the message id
  of each send (`mark_scheduled`, the newest 512 kept); `NativeRuntime::execute_owned` asks at the start of
  every turn whether it counts (`enter_turn`): a root turn whose message id is marked does not, and its
  chat is remembered as one a schedule drives, so that the goal turns that follow (`origin` `goal`) do not
  count either until a person writes in it; a child's turn does not count while its root chat runs a turn
  that does not. The turn's loop then runs inside a task-local (`in_turn`), which every provider request
  made in it reads (`counts_now`), so two turns side by side never mix. Requests outside a turn (a title,
  a review) count. Separately, every round of the office's loop reads the idle time
  (`desk::unattended`: 30 minutes without a key press or a mouse move) and sets one flag for the whole
  process, off or on, so nothing counts while nobody is at the computer. The flag stays off while the
  office's admin lets those tokens count: the loop keeps what the last presence answer said
  (`shop.fairPlay.countsUnattended`) in memory, `false` until a server says so, and unchanged while the
  office is off or cannot be reached, so an app that has not heard from its office since it started leaves
  them out. A request that did not count is still remembered by its id, so only what grows after it counts
  again adds to the day.
- A view's `status.phase` is `banned` when the server answered a presence with `403` `banned`: the view
  then holds no people, shop or leaderboard, the page says the admin closed the office to the user, and the
  loop asks again every two minutes. A refusal `adminOnly`, `muted` or `banned` of a single request reaches
  the page as the request's `refused`, like the shop's other codes.
- The page is `/office` (`OfficePage`), a global page like the Board: the **Office** row under New chat in
  the session rail, and **Open the office** in the command palette. The room fills it; beside it are the
  connection, how many are working, around and asleep, the user's own tokens today, the leaderboard (Day,
  Week, Month) and everyone in a list, which is also what a screen reader reads.
- The notice (`OfficeNoticeHost`, in the app shell) is shown once, at the first start that has an office
  server address: it says the office is on and what is sent. Any of its buttons records `informedAt`, so
  every window closes it and it never comes back. Turning the office on or off in Settings records it too.
- Settings › Jira, Bitbucket & Office has **Join the office** (the switch), **Show my status** (`shareStatus`)
  and **Office server** (the user's own address, saved when the field is left; empty means the built-in one).

## The room

Three.js with an orthographic camera at an isometric angle, low-poly and soft: pastel colours, rounded
shapes, soft shadows. The floor is laid with wooden boards, the walls are panelled to the window sills, bordered rugs lie
under the desks with pendant lamps over them, and a string of lights hangs along the back wall
(`room/dressing.ts`; laid out from the room's size alone, so it is the same on every computer). The windows
look out on hills with firs under the sky, green by day and dark by night (`room/outlook.ts`). In the back
corner on the left is the **kitchen** (`room/kitchen.ts`; its place is `KITCHEN` in `room/wander.ts`, and
walks and things for the office keep off it): a fridge, a counter as high as a desk with a sink and a
coffee machine, a shelf of cups and a board with its name on the wall, and a striped mat before it. The
softer things (the kitchen, the New Year decorations and what the shop sells from `room/goods/`) are made in
one workshop, `room/kit.ts`: a builder puts coloured shapes into a kit, the shapes of one surface become one
mesh with a colour per corner, and the same thing on many desks is made once. Each person has a desk segment in their own colour, a chair, a monitor and a
character whose skin, hair, shirt and desk colour follow from their id, so everyone keeps their look on
every computer, until they choose one: then their figure wears their `look` and the desk, chair and mug
keep the colours of their id. A woman's figure is a little narrower, with lashes and lips; a man's a little
broader, with brows and the beard he chose; a neutral one is neither. Long desks of up to six pairs of
seats each fill the room in rows.

- `working`: upright, typing, the monitor lit with lines of code.
- `idle`: leaning back, a mug in hand, the monitor dimmed.
- `offline`: head on folded arms, slow breathing, rising `z`s, the monitor off.

While no agent of theirs works, a person's `calendar`, `active` and `away` show too (`shownState` in
`officeTypes.ts`): working comes first, then the calendar, then using the computer, then the computer
going unused. A person at the computer sits as one whose agent works, typing at the keyboard under a lit
screen (`poseOf`), with a blue dot and **At the computer** in the list. A person in a meeting stays at
their desk (a call at the desk is a meeting too) with **In a meeting · until 14:30** after their name and a
violet dot; out of office is the same in orange. A person who is away has an empty chair: the figure is
gone and their name tag, with **Away · 12 min** (said again every minute) and a ring for a dot, hangs over
the chair, and so does a speech bubble of theirs. Only someone around and nothing more gets up for walks
(`staysSeated`); a walk to a window or the cooler they choose still happens. The list beside the room says
the same, and its count says how many work, are at the computer, are around, are away and are asleep.
The user's own figure is never away, and while they share their status it is at the computer, since they
are looking at the room; times are shown on this computer's clock (the
server's minus `clockOffset`).

An admin of the office (`people[].admin`) is named in the room and in the list like everyone else, with
no mark before the name; their shop and figure editor offer the admin's own things: on the figure a golden crown with a red velvet cap and jewels, and a red royal
cape with an ermine collar and a clasp; on the desk the ADMIN name plate, the ban hammer and the goblet;
in the lounge the server rack with a crown on it. Unlike everything else in the room, which is put
together from Three.js shapes in code, these are modelled in Blender: `room/models/admin_models.py` is
their source, a script that builds and bevels each one and writes `room/models/adminModels.json`
(positions, normals, and a named material for each group of triangles, sorted so that the same script
always writes the same bytes), which `room/models.ts` reads into the room's own materials when the page
loads. To change one, edit the script and run it:
`blender --background --factory-startup --python webview/src/pages/OfficePage/room/models/admin_models.py`
(Blender 5; `-- --previews <folder>` also renders a picture of each).

Everyone sits at their `seat` (`seatNumbers` in `room/layout.ts`): seats go two by two across a desk,
six pairs to a desk, then the next row, and an empty seat is a bare desk top.

A person who is around gets up now and then (`room/wander.ts`): the figure stands up beside its chair,
walks the aisles to a spot (the water cooler, the bookshelf, the kitchen, the back walkway to look out of the windows,
or anywhere along the walkways), stays three to seven seconds with its mug and walks back the same way to
sit down. The aisles are a ladder: a walkway past each end of the desks and one behind every row of
chairs, so a walk never crosses a desk, a chair, the bookshelf, the cooler or a plant. A figure out
walking whose person starts working or falls asleep, or whose desk the camera comes close to (the Shop and
Figure tabs), heads straight back, hurrying, and sits; working and sleeping figures stay seated. The desk,
the chair and the user's ring stay where they are; the name tag walks with the figure.

Every computer shows the same walk at the same moment. Nothing is drawn by chance and nothing is stepped
frame by frame: the time after a person became idle (their `since`) is cut into 75-second slots starting
20 seconds in, by when every computer has heard of the new state. Each slot holds at most one walk, which
starts in the slot's first 25 seconds and is over before the slot ends (a way out is at most 12 metres);
whether there is one, when it starts, where it goes and how long it stays follow from a hash of the
person's id, `since` and the slot. Every moment of a walk is laid out in advance (up, turns, legs, the
stay, the way back, down), and the figure is put where its walk is at now on the server's clock
(`Date.now()` plus the view's `clockOffset`); the figures' own small motions (typing, a sip, breathing,
the screens' code) go by the same clock. A computer takes up a walk only as it begins, or anywhere along
it when it first draws the room or shows it again after the page was hidden, so one that hears late of a
change never makes a figure jump: it may sit out that one walk and is in step from the next. A walk called
back goes from wherever the figure is on that computer, so the way back can differ by the few seconds the
computers heard of it apart; the person then sits on every one.

The room is drawn by day while the app's theme is light and in the evening, with desk lamps and a warm
light over each desk, while it is dark, until the sun or moon button in the room's corner chooses the other
(`light.ts`): the choice is kept on this computer only (`aibridge:officeLight` = `day` or `night` in
localStorage), every window of the app follows it, and pressing the button back to what the theme shows
forgets it, so the room follows the theme again. With
reduced motion (on Windows, Settings › Accessibility › Visual effects › Animation effects off, or
"Adjust for best performance", common on remote and virtual desktops) or low-resource mode the room is
drawn still, and a line over it says which; its **Play anyway** animates the room on this computer only
(`aibridge:officeMotion` = `play` in localStorage) and **Keep still** takes that back. It draws at most 30
frames a second and stops while the page or the window is hidden. The camera pans and zooms (drag, wheel)
and turns around the room: a drag with the right mouse button, or the two turn buttons beside the reset
button in the room's lower corner, 45° a press, gliding unless the room is still (`room/view.ts` holds the
view's maths). How near it comes is a matter of metres, not of a fixed zoom: zoom 1 shows the whole office, so a
limit in zoom kept the user further off with every desk, lounge or garden added (`closestZoom`). It always looks down at the same angle. The room has four walls, and the ones between the
camera and the room are left out with what hangs on them, so the room is always seen cut open toward the
viewer, whichever way it is turned; at first that is the front and the right wall, as before. The reset
button puts back the first view, turned as at first. The user's own chair has a ring and their name tag is
yellow. Over a figure stands only the dot of its state (user decision, 2026-12-22: the names took too much
room). The name tag opens while the pointer is on the figure, its desk or the dot, and while a speech
bubble of theirs is shown (`showNames` in `room/OfficeScene.ts`); the visitor, who has no dot, shows nothing
until then. A computer that cannot draw WebGL gets a
sentence instead, and the list beside it still shows everyone.

Each desk is drawn from its owner's `desk`: every slot that holds an item this app knows shows that item
(`room/items.ts`, one builder per catalog id) in the slot's place (`room/desk.ts`), and every other slot
shows what a desk starts with (a plain monitor, keyboard and mouse, a mug, and a lamp, books or a plant
from the person's look). An id this version does not know is drawn as the plain thing, so a newer server
breaks no older app. Screens follow the person's state like the plain monitor; RGB gear cycles its
colours, a lava lamp's blobs rise and a desk clock tells the time. The Shop tab beside the room draws a
picture of each item once with the same models, tries a chosen item on the user's own desk while the
camera comes close to it, buys after a second click and puts owned items on or off the desk.

A desk's copy slots (`lamp.2`, `room/deskKeys.ts`) are drawn like its slots, each at its place in the
arrangement, and hold nothing of their own while empty. While the server keeps copies (its shop has
`copies`), a thing chosen for a slot that already holds something bought, the same thing or another of
its kind, goes into the first free copy slot instead, at the free spot of the desk top nearest the slot's
own place (`room/deskSpots.ts`): the thing's outline, measured once from its model (`room/deskOutlines.ts`),
kept 1 cm from every other thing's outline (a mat only from mats, and everything else from all but mats)
and 2 cm inside the desk top, searched on a 2 cm grid, ties going further back and then further left, so
every computer finds the same spot. It is tried there, and **Buy another** buys it there, sending the copy
slot and the spot as its `slot` and `place`; one the user owns that is off the desk is put there the same
way. Where the desk has no free spot, or every copy slot is taken, it is not tried on the desk, and its
buy and put-on buttons are off with a line that says the desk has no room for it; from the ninth of a thing
on it is no longer sold. Bought or put on, a desk's thing is let go of, so the shop does not try one
more beside it, and it stands at its place at once, though the shop's answer carries no arrangement and
the next presence brings the place. The list counts what the user has (`×2`), and **Take off the desk**
takes the last copy off first. A thing that comes in colours (the leopard mouse pad, `room/itemColors.ts`)
shows them under its name: a colour chosen before it is bought or put on is only tried, and one chosen while
it stands on the desk is kept at once (`EQUIP_OFFICE_ITEM` for the same slot), the last copy's first. A server without copies is asked as before: one of each, a thing in a slot replacing
what stood there.

The Figure
tab (`LookPanel`) changes the user's own figure in the room at once, with a picture of it from the front
(`room/portrait.ts`, drawn once a change), and only the user sees it until they save; **Surprise me**
picks at random for the chosen build, and **Back to my automatic look** takes the saved look away.

What a person wears (`people[].wear`, `room/wear.ts`) is drawn over their look: a top's pattern is painted
on the torso (a canvas texture laid on the capsule, so a club's stripes, a suit's lapels and tie or a
jersey's crest go round the body) and its colour on the sleeves, to the wrist for long sleeves, with a
collar, a hood, a bow tie, a fur trim or pearls where the top has one; a skirt, its own or a dress's
(`room/skirts.ts`), hangs from the hips over bare legs or tights as one cloth whose poses are morph targets:
standing, at a step's widest, over the thighs of a seated figure and on a low seat; a scarf winds round the neck with its two
ends hanging in front, in the club's colours; a hat sits on the head, hair that would poke through it cut
short, and the name tag rises over a tall one. A crown stays a crown: an admin who wears one wears no hat.
An id this version does not know is not drawn. The **Clothes** side of the Shop tab sells and puts on and
off what can be worn, tried on the user's own figure in the room first, with a picture of each piece on a
figure, sorted into groups (`wearGroups.ts`: shirts, knitwear, jackets, suits, dresses, trousers, skirts, hats,
scarves and what is for fans). The pictures are always lit as by day.

The **My things** tab (`BelongingsPanel`) lists what the user owns, apart from the shop: clothes, put on and taken
off with a click, the things for their desk, with **Arrange my desk**, and what they bought for the office, with
**Move** and **Put away**. It buys nothing, and each of its sides leads to the same side of the shop.

A bar over the bottom of the room says something to everyone: Enter sends, Escape clears, a counter shows
from 240 characters, and while the office is off, not connected or its server has no chat it is turned off
with the reason. A line the server refuses stays in the box with the reason over it. Each line shows as a
bubble over the speaker's figure, above the name tag (`room/bubbles.ts`), for 6 seconds and 60 ms a
character, at most 15, and then fades; a new line from the same person replaces the bubble and starts its
time again, so bubbles never pile up over the neighbours. A line from someone who is not in the room is
not shown. The bubble hangs from the figure, so it goes where the figure goes and moves to a new figure
when the look changes. Its text is set as text, never as markup. Drawn still, a bubble shows and goes
without fading. The user's own line shows when the server accepts it, once.

The button at the start of the bar opens the recent lines over it (`OfficeChatHistory`): who said each, the
user's own as **You**, at what time, and what, oldest first, at most 300 of the last half hour. The list
follows the newest line while it is scrolled to its end. While it is closed the button counts the lines
someone else said since, and says so to a screen reader. Whether it is open is kept on this computer
(`localStorage` `aibridge:officeChatHistory`).

### Doing something in the room

A click (a press that moves less than 6 pixels and lets go within 0.7 seconds, so a pan is never a click)
on a window, the water cooler, one of the two big plants in the corners or a thing of the office opens a
small menu there (`RoomMenu`): **Look outside**, **Drink water** or **Water the plant**, for everything else what one
does with it and **Carry**, which get the user's figure up to do it ([Walking about](#walking-about)), and for the
user's own thing **Move** and **Put away**. A click on something the user bought that stands on their own
desk offers **Take off the desk** (`EQUIP_OFFICE_ITEM` with a null item, as the button of **My things** does), so
clearing a desk needs no visit to the shop; what every desk starts with, and a thing only being tried there,
offer nothing. The pointer becomes a hand over what can be clicked.
While the office is not connected, the user is not in the room, or a thing is being placed or the desk
arranged, the item is shown dimmed with the reason.

The choice goes to the server (`INTERACT_IN_OFFICE`), and the user's figure walks there on every computer:
it gets up 1.2 seconds after the server took it, walks the aisles (to the back walkway in front of the
window, the left walkway beside the cooler, the corner of the plant, or across into the lounge), does it
there (`room/acts.ts`: looks out with its hands behind its back for 9 seconds; fills a paper cup at the
cooler and drinks for 6; tips a watering can over the plant for 5), and walks back to sit down, carrying
the cup or the can both ways. Like a walk of the room's own, the whole walk is laid out in advance from the
server's `at`, the chair and the room, so every computer shows the same figure at the same moment; one that
hears of it only after it began shows it only when it next draws the room afresh, never with a jump. A
second thing the person asked for waits until the first is over, and a wander of the room's own under way
then is let finish first. It works whatever the person's state: a working figure gets up too.

### The cats and their bowls

Two cats live in the room (`room/cats.ts`, the figures in `room/catFigure.ts`): `ginger`, a tabby that leaves
for another spot every 24 seconds and plays, sits and washes itself, and `black`, which walks a third as fast, once in
160 seconds, and lies or sleeps in between. As with the visitor, where each is follows from the room, the bowls and
the server's clock alone, so every computer shows them at the same place. They keep off the desks, the chairs and
what stands about, and are in nobody's way.

They never sit on each other or walk through each other (`CatPair`). The black one goes its ways as if it were alone,
and as those are known ahead the ginger one gives way: it settles only at least 0.7 m from where the other is or comes
by during that slot, and of the ways there it takes the first that stays 0.42 m clear of the other: in the middle of
the walkways or 0.45 m beside it, at once or up to 8 seconds later. If there is no such way it takes the one that comes
least near. A way once chosen is kept, and so are the fillings heard of, so a cat never jumps.

Their bowls (`room/bowls.ts`) stand on a mat by a wall, at the first place where nothing of the office stands; it is
kept clear as a block of the floor is, and no cat rests by it. The bowls stand 0.88 m apart and each cat has its own
side of each, so both eat from one bowl, or one at each, without waiting for or touching the other. Food lasts four hours and water five, the server's word (`lasts`), and the
level sinks from full to nothing in that time on every screen by itself. A click offers **Fill** with how full it is
and who filled it last (`BowlsMenu`), dimmed while it is nearly full; walking about, `E` does the same (`fill` in
`room/uses.ts`). The figure pours from a bag or the watering can (`room/acts.ts`), the level rises with the pour, and
both cats come to it a few seconds later. While a bowl is empty they sit by it, and a bubble over the one there says
so now and then. A click on a cat strokes it: a purr in a bubble, on this computer only. A server from before them
sends no `bowls`, and there are no cats then. Filling costs nothing and earns nothing.

### Walking about

**Walk around** in the room's corner (or a use in a thing's menu) gets the user's figure up beside its chair, and
the camera comes in behind it (`room/chase.ts`): it follows, a drag looks around, the wheel goes nearer and
further, and what stands between it and the figure is drawn see-through (`room/seeThrough.ts`).

| Key | What it does |
|------|------|
| `W` `A` `S` `D`, the arrows | Walk, as the camera looks; `Shift` runs |
| `E` | Uses what is in reach, and ends what the figure does |
| `G` | Takes up what is in reach, and puts down what is carried |
| `Q` `R` | Turn what is carried, 15° a press |
| `1` to `4` | Wave, dance, clap, cheer |
| `Esc` | Ends what the figure does; else puts what is carried back where it stood; else goes back to the desk |

A click on the floor walks there and a click on a thing goes to it and uses it, so everything works without the
keys, as it does with the buttons of the bar at the foot of the room (`WalkBar`), which also names what is in reach
over the thing itself. The keys are the page's own only while the user walks and nothing else has them: not while
they type in the chat bar or a menu, a list or a dialog is open. The figure goes back to its desk by itself after
ten minutes without a key or a click, and when the user opens the Shop or the Figure tab, or the room stands still.

What is in the way (`room/roam.ts`) is what the room draws: the walls, the desks with their chairs, the shelf, the
cooler, the plants, the kitchen, the gift robots' pad, the tree and every thing of the office but the rugs; an arc
lamp only by its foot. Nobody walks out into the garden. The figure is a circle of 24 cm that slides along them, and a click's way around them is found on a
grid. Someone sitting at their desk is in nobody's way, and two who walk pass through each other.

Every thing has a use (`room/uses.ts`, and a test fails when the shop sells one without): seats are sat in, one
person a seat, the rocking chair rocks, the piano is played, a book is read at a bookcase, one writes on the
whiteboard, plays at the arcade machine, feeds the fish, pats the cat on its tree and the giant teddy bear, looks into
the mirror, dances at the jukebox, warms up at the fire, stretches on
a rug or the yoga mat, has a coffee at the coffee table or the coffee cart, waters a plant and checks the server rack; lamps and the fire turn on
and off. A café table seats four, each from the side of their chair. The room's own things have theirs: windows, the
kitchen, the cooler, the corner plants, the bookshelf, the poster, the
clock, the tree and the gift robots. The music box, a foosball table, a snowman and a person open what a click from
outside opens. What only looks like something (a book, a game, a coffee) is a gesture of the figure
(`room/gestures.ts`) and costs, earns and stores nothing.

A thing is carried in front of the figure, above the floor, and its outline on the floor shows where it would
stand: in the lounge beside what stands there (`settleLounge`), among the desks at the nearest free spot, by the
rules of [placing](#the-lounge-and-the-offices-things). Put down (`PLACE_OFFICE_ROOM_ITEM`), it stands there for
everyone. In someone's hands it is on every computer in their hands, and nobody else can move it. What a walk that
ends another way still carries (the page closed, the app lost) stands where it stood, since nothing was saved.

The user's own figure moves on their computer at once. What the server passes on of the others (`roamLink.ts`,
`room/Roaming.ts`) is drawn 0.32 seconds late, between the two places it is known at, so it glides; the page asks
some eleven times a second while the user walks, seven while someone else does, rarely while its window is hidden,
and not at all while nobody walks, which the presence tells it. A figure whose walk is over goes back to its chair
by itself on every computer. While the room stands still nobody walks in it: everyone is drawn at their desk.

### The music box

While the server has a music box, one stands against the left wall between the bookshelf and the water cooler
(`room/jukebox.ts`, `jukeboxSpot` in `room/wander.ts`; people, things and snow keep off it). While a song plays
its lights run, the record turns and notes rise from it, by the server's clock.

- A click on it opens the menu: **Play music** opens the box (`MusicDialog`), **Buy a coin** buys one for its
  price. The box lists the songs with their length, the user's coins and tokens, what plays and what waits. A
  song that plays or waits is dimmed, and every song while the user has no coin. The same list opens from the
  side panel, for someone who cannot click in the room.
- `MusicPlayer`, in the side panel under the tabs, stays there whichever tab is open. It shows the song, its
  artist and who put it on. On every other page `RailMusic` shows the same at the foot of the session rail,
  above the user menu, while a song plays; a click on it opens the Office page. With the music turned off it
  is gone from the next song on.
- The sound is `OfficeMusicProvider`'s, which stands in the app shell over every page. It is YouTube's own player (`SongFrame`), started where the office is in
  the song and moved there again when it is more than three seconds off (a slow start, an advertisement). The
  player is not shown: it stands see-through in the window's corner, 200 by 200 pixels, since a browser slows
  down a frame it does not draw. When it waits or is paused for four seconds (a phone's browser starts no
  sound before a touch, a media key paused it), the cards offer **Start**. Under it is this computer's volume, 40 of 100 at first, and a button that turns the music off here: the player is then
  not loaded. Both are kept in `localStorage` (`aibridge:officeMusic`) and sent nowhere.
- The app learns of a song at once, from the chat's wait (`room`, see `POST /v1/chat/wait`), and a song's
  player is opened up to 8 seconds before the song starts (`READY` in `room/music.ts`), beside the one that
  still plays. It loads and waits (`autoplay=0`) and is told to play at the start, so the time YouTube's
  player takes to load is not heard as a delay. A player ready only after the start begins where the office is.
- Music plays on every page of the app shell while AI Bridge is open, a minimized window included, and a
  song goes on from page to page in the same player. With two windows open one of them plays (a Web Lock);
  the other says so. On a paired device it plays only while its Office page is open, since the computer
  plays already.
- The page loads no script of YouTube's. It shows a frame of `https://www.youtube-nocookie.com/embed/<video>`,
  the only outside address `frame-src` of the app's policy allows, and talks to it with `postMessage`, taking
  messages only from that frame and that origin. When YouTube refuses the video there (some labels allow it only
  on some addresses, so a paired device that opens the app by a number address can meet it) or cannot be
  reached, the card says so and offers **Open on YouTube**.

### Foosball

A click on a foosball table (`fun.foosball`) offers **Play**; a click on someone's figure **Invite to foosball**
while a table stands in the office. The code is in `OfficePage/foosball/`.

- `OfficeFoosballProvider` stands in the app shell over every page, as the music does: the table's window
  (`FoosballDialog`: coins, who gets the share, the computer's three levels, people to invite, the week's winners),
  the invitation's card, the card while one's own waits, and the match over the window. The window that started or
  accepted a match plays it (`sessionStorage` `aibridge:officeFoosball`), a page loaded again goes on with it, and
  the table's menu offers **Back to the match** in another.
- `sim.ts` is the game: the ball, eight rods, a fixed step of 1/240 s, no Three.js. `opponent.ts` plays the
  computer's side with the same input a person has; a level is how late it sees the ball, how far off it aims and
  how fast it slides.
- `MatchRunner` plays one match. The one who started it runs the game and says where everything is; the guest says
  what their hand does and moves a copy of the game on between two frames, so their own rods answer at once. On each
  frame the copy is put right, and what the ball was off glides away over a tenth of a second. A side unheard for 2.5
  seconds makes the game stand until it is back.
- `link.ts` asks the server one question after another, 30 times a second for a player and 10 for a watcher, never two
  at once. The bridge writes no log line for these.
- `TableScene` draws the table up close with a renderer of its own, from the user's own side, so everyone attacks to
  the right. The room behind it stands still meanwhile. The sounds are made in the page (`sounds.ts`); off is kept in
  `localStorage` (`aibridge:officeFoosballSound`), as is the level (`aibridge:officeFoosballLevel`).
- In the room the players walk to the table's long sides and stand there until the match is over
  (`room/foosballSpot.ts`), and the table shows the game from the same frames. `FoosballScores` has the score over the
  room. A page that is hidden or a room that stands still asks for no frames.

### Gifts

While the server has gifts on, a click on someone else's figure opens the menu with the gifts the shop
sells (`giftsForSale`, drinks first, then something to eat; each with its price): tea, ayran, Turkish
coffee, lemonade, a latte, salep, hot chocolate, a simit, a gingerbread man, a slice of cake and baklava. An item is dimmed with the reason
while the person is not at their desk, the user has a gift under way to them already, three are under way
to them, or the balance is below its price (`giftBlock`, the server's own rules); the server decides. The
user's own figure opens nothing. A refusal is a toast; a gift that reaches the user is a toast too, with
who sent it.

Half of a gift's price goes to the person it is for, rounded down, the moment it is sent. From a server
that does so (its shop's wallet says `received`), the menu's caption says that half goes to them, the
toast of a gift that reaches the user names the tokens that came with it (the gift's `tokens`), and the
wallet line of the shop says how much came from gifts beside what was earned and spent. Those tokens can
be spent as any others but never count as usage: not on the leaderboard and not against fair play.

Each gift has a robot of its own (`room/robot.ts`), white with a dark visor, glowing eyes and a tray on a
boom over its head. Robots wait on a pad at the end of the kitchen's counter, drawn only while the server has
gifts on. Everything follows from the gift's `start` and the room (`room/gifts.ts`),
so every computer shows the same robot at the same moment:

- The gift stands ready on the kitchen's counter at `start`. The robot turns to it, slides its boom over the
  counter, takes it onto its tray and turns back into the room.
- It leaves the pad soon after `start` and rolls at 1.8 metres a second (a longer way faster,
  so a trip takes at most 14 seconds) along the back walkway, down the side walkway and along the desks'
  aisle, and stops beside the chair on the person's right. Its boom slides out over the desk and down,
  sets the gift beside the keyboard and comes back, well within the 30 seconds the server allows it.
- While the gift is on the desk the person stays in their chair; one up and walking comes back to it.
  They drink or eat it in sips spread over `lasts`, three to ten of them with a pause between each, at
  moments that follow from the gift: the right hand reaches the desk, lifts the glass or the plate to the
  mouth, tips it (a glass more, a forkful not at all), sets it down and rests beside it. What is left goes
  down sip by sip: the tea in its tulip glass, the coffee in its cup, the simit bite by bite, the slice of
  cake smaller, the baklava a piece at a time: six pieces, one for each bite, each leaving the plate as
  the hand lifts it and gone once it reaches the mouth, as the cake's forkful is. A sip is let pass while the person is away from the desk, walking or doing something in
  the room.
- When `lasts` is over the same robot comes back, takes the empties onto its tray, goes back to the
  pad and sets them down on the counter, before the server forgets the gift 60 seconds later.

A drink is held a little larger than it stands on the desk (`HELD_SCALE`), since a figure's hand would
hide a tea glass at its own size.

### The office's visitor

While the presence answer names a `visitor` (`room/visitor.ts`), a figure of their own walks the office's
walkways: a man with grey hair, glasses and a moustache, in a light-blue dress shirt and dark trousers, with
the name the server sent over his head in a tag of its own. He has no desk, no seat and no place in the
list or on the leaderboard. His visit is cut into 40-second stops from `since`: in each he walks from the
last spot to the next along the walkways and stays there at least 10 seconds, facing what he looks at.
The spots are behind every chair, on the walkway behind it, looking at that person's screen, the water
cooler and the bookshelf, and under each window of the back wall. While people are at their desks
(working, at the computer or around, not away, asleep, in a meeting or out of office), two stops of three
are behind one of their chairs, and every other stop while only one of them is there; the rest are at the
cooler, the bookshelf or a window. Stops in a row are picked from spots at places of their list of another
evenness, so he never stops twice in a row at one spot while there is another. Which spot follows from a
hash of `since` and the stop, so every computer shows him at the same place at the same moment, and he is
drawn only between `since` and `until` on the server's clock.

Once in as many minutes as the office's admin set (`talkMinutes` of the presence answer's `visitor`: 0
never, 1 at every chair, 10 from a server that does not say), when he reaches a chair he says a word of
encouragement to the person in it, by their first name (`visitTalks`): the visit is cut into stretches that
long and he speaks at the first chair of each, in turn at an even and an odd stop, so everyone is spoken to
sooner or later and every computer hears the same. At the other chairs he only looks. It is one
of twelve lines of the app's own (`office:visitor.words`, in the language of each computer), chosen by
the same hash, so everyone sees the same line at the same moment. It shows as a speech bubble over his
head and among the chat's recent lines, marked as the visitor's, for as long as the visit lasts; it is
never sent to the server, and when he leaves his lines leave the chat with him. A computer says a line
only while it shows the room, so one that opens the room in the middle of a visit has only the lines from
then on.

### The season

While the presence answer says `theme` `newyear` (`room/season.ts`), the room is dressed for New Year. The
building stands in a garden in the snow with firs at its corners, the windows look out on snowy hills, and
it snows outside, round the building and never in it (at most 1,600 flakes, each falling and swaying by the
server's clock, so the snow too is the same on every computer and stands still with the room; a flake that
would be seen in front of the room is left out, since the walls on the viewer's side are not drawn and it
would seem to fall inside). A fir with ornaments, blinking lights and a golden star stands in the front corner
on the right, a corner the office's things keep free, and under it lies a present for everyone in the room,
up to fourteen, each in the colour of that person's shirt. Garlands with lights and wreaths hang on the
walls, and a sign on the back wall counts the days to the last evening of the year and greets the new one
through January (`countdownAt`, by this computer's own calendar). Also everyone wears a Santa hat over what they wear (a
crown stays a crown, and the shop's two New Year hats, the elf hat and the antlers, stay on: `newYearWear`),
except whoever took it off on the Figure tab (`seasonHat` `off` in their look, which
every computer honours and which lasts until they put it back on); and the visitor comes as Santa Claus, in a red suit with white fur and a belt, a
Santa hat and a white beard. When the theme goes, all of it goes, on every computer at the same push.

### The garden and its snowmen

The snow of the garden (`room/garden.ts`) lies in soft waves a little under the office's floor, some two
metres wide round the walls of the desks' floor and the lounge. It is for snowmen, which the office server
keeps while the office is dressed for New Year (`snowmen` in the presence answer, read by `readSnowmen` in
`room/snowman.ts`, drawn by `room/snowField.ts`; a server before snowmen sends none, and then the garden is
only looked at). A snowman's place counts from the back left corner of the desks' floor and is never less
than 0, so people build before the front wall and right of the building, not behind it or left of it. One
whose place is indoors, built by an app from before the garden or before the office grew, stands at the
nearest free spot before the front wall, the same one on every computer (`gardenSpot`).

- **Rolling a ball.** Held still for a moment on the snow, the left button starts a ball there instead of
  moving the room; the ball turns and grows while the button stays down, from 6 to at most 32 centimetres
  across its radius, and stops growing where the snow around has no room for it. Letting go asks the server
  for it (`BUILD_OFFICE_SNOWMAN` `roll`, the place and the radius); Escape drops it.
- **Stacking.** A ball or a snowman taken by the mouse moves with it, held where it was taken; let go on
  another one (a ring shows which), it goes on top of it (`stack`, the larger ball at the bottom), three
  balls at most. Let go on free snow, it stands there (`move`); anywhere else, it goes back.
- **Dressing.** A click on a snowman, or holding the button on it, opens its menu: who rolled it, and coal
  eyes, a carrot nose, a scarf and a top hat to put on or take off (`decorate`). A snowman of two or three
  balls has stick arms.

What the user does shows at once and stays until the server's answer; a refusal (no room for another
snowman, too tall, melted, no longer New Year, too many at once, or a server older than snowmen) is a
toast, and the snowman goes back as the server has it. Anyone in the room may build, a muted person too.

### The whiteboard

A whiteboard someone bought for the office is written on. A click on it, or E beside it while the user walks
about, opens it (`WhiteboardDialog`): every note in handwriting and its pen's colour, with who wrote it and
when, a box for a new one with four pens and a count, and on each note a bin (one's own, or on one's own
whiteboard) or a flag that reports it. In a corner no figure can get into it opens all the same. While it is
open the figure that walked there stands writing.

It has two faces, each with notes and room of its own. It opens at the face that was clicked
(`OfficeScene.faceAt`) or that the figure stands before (`uses.ts`, `sideAt`): someone who walks round it writes
on its back. Two tabs over the notes, **Front** and **Back**, turn to the other face without walking. A server
from before the backs has the front alone, and then so has the dialog.

The notes stand on the board in the room as well (`room/whiteboard.ts`, drawn on a canvas in two columns, the
letters as large as they fit), so everyone who looks at it reads them, by day and at night. What a refusal
means is said under the box, and what was typed stays. With a server from before it, or with writing turned
off, the whiteboard is only written at as a gesture, as before.

### Campaigns in the shop

While the presence answer has `campaigns`, every side of the Shop tab shows a card for each under the wallet
(`CampaignCards`): its name, what it takes off, its last day, and each freebie with how far the user's
spending is or that it is theirs. A cheaper thing has a mark with the percent on its picture and its old price
struck through before the new one (`Price`, `DiscountBadge`); the gift menu says the percent before a gift's
price, and the music box's songs what a coin cost before. The desk's and the clothes' sides have a **New Year**
filter for the things with that `season`, campaign or not.

### The lounge and the office's things

The **Office** side of the Shop tab (`RoomShopPanel`) sells things for the office: seating (a bean bag,
an armchair, a rocking chair, a sofa, a hanging egg chair, a giant teddy bear), plants (a monstera, a ficus, a
palm), furniture (three rugs, a coffee table, a café table with four chairs, a whiteboard, a bookcase, a
full-length mirror, a vanity table, a clothes rail, a coffee cart, a fireplace with stockings), lighting (a
floor lamp, an arc lamp, a reindeer of lights) and fun (an aquarium, a jukebox, a foosball table, an arcade
machine, a piano, a cat tree, a yoga corner), drawn by `room/roomItems.ts` and `room/goods/`. They stand in the **lounge**, a carpeted floor of 6 by 6.4
metres beside the desks' floor, on its right, from the back wall forward, with walls of its own and a
window of its own; the desks' right wall opens into it (`room/lounge.ts`). It is drawn only while something
stands in it or the thing being placed is in it, so an office that bought nothing looks as before.

They can stand **among the desks** too (`room/officeFloor.ts`): anywhere on the desks' floor that is not
a desk with its chairs and the room to stand up beside them, a walkway (with a figure's width to spare),
the bookshelf, the cooler, the kitchen, a corner plant, the strip on the right that leads into the lounge, or the front
right corner kept for the New Year tree. Only while a thing among the desks stands in front of the last
row, or the one being placed is there, does the room have 1.8 metres more floor there, for a sofa or a
table where the walkways leave none. A place there is kept from the back wall and the left wall, so things stay put when rows of
desks are added in front; a thing whose place is no longer free (a new row took it, or another thing
stands there) stands at the nearest free spot, found in rings of 10 cm around it, ties going further back
and then further left, in the order the things were bought, so every computer draws it at the same spot.
A thing among the desks is in the way of the walks like one in the lounge, and a plant there is watered
from the walkway nearest it.

Choosing a thing starts **placing** it (`PlacePanel`): it stands with a yellow ring around its foot at a
free spot among the desks, on the floor the office has, the one nearest the middle of the back wall; only where
the office has no such spot does it start on the strip in front of the last row, and then in the lounge.
The office grows only when the user takes it outside: dragged past the right wall it goes into the
lounge, past the last row onto the strip, each drawn as it is needed and gone again when the thing comes
back, and the camera frames the room anew once the drag ends. **Among the desks** and **Lounge** in the
panel move it to a free spot of the other floor; while it is placed, the floors are one, so a drag
carries it from one to the other. It follows a drag (taken by itself it keeps the offset
at which it was held; a press elsewhere in the lounge brings it there), the wheel over the room turns it
15° a notch, Q and E and the panel's buttons turn it too, the arrows move it 10 cm (50 cm with Shift) as the
screen shows the floor, and Escape cancels. In the lounge its outline, turned, stays inside the lounge with
5 cm to spare; among the desks it stands at the free spot nearest where it is dragged; either way its middle
stays within the server's limits, in centimetres and thousandths of a radian as it is sent.
**Buy** buys it there (`BUY_OFFICE_ROOM_ITEM`), with the price and what is left shown above; for a thing
the user owns already **Save** moves it (`PLACE_OFFICE_ROOM_ITEM`). The user's own things are listed above
the catalogue with **Move** and **Put away**, or **Place** for one put away. Anyone can carry a thing to another
place while they [walk about](#walking-about), unless the admin leaves that to its buyer; only the one who bought it
can put it away, and the server refuses anyone else. A plant bought for the office can be watered
like the corner plants, the aquarium's fish swim, the jukebox and the arcade machine blink, and the lamps
light up in the evening.

### Arranging one's own desk

A desk is built with its owner's `arrangement` over the standard places (`PLACES` in `room/desk.ts`), and
a desk is built again when a place changes (`deskKey` includes the places). **Arrange my desk** in the Shop
tab and in **My things**, shown while the app is connected to a server that keeps arrangements, turns the side panel into the
arranging controls (`ArrangePanel`) and hands the user's desk to the room's arranger (`room/arrange.ts`;
the place maths are `room/places.ts`):

- **The camera** turns to the front of the desk, its owner's side, whichever way the seat faces (a seat
  on the far side of a desk included), and looks down at it from 52° above, the short way round. It comes
  close until the desk top, and what stands on it, fills about four fifths of the view, a little above the
  middle so the room's foot stays clear; never farther than the Shop tab's own close view.
- **The desk alone.** While arranging, the rest of the room is left out: the floor, the walls and what
  stands in the room, the other desks and people, and the user's own chair, figure and name tag. Only the
  user's part of the desk is drawn, on legs of its own with the divider along its back edge, a soft shadow
  and, in the evening, a warm light of its own, so the desk top is the only place a thing can go, and a
  thing cannot leave it (below). The turn buttons in the room's corner turn the view around the desk, 45° a
  press; the room's pan, zoom and right-drag turn are off while arranging, so they never fight a drag, and
  the reset button brings the view back in front of the desk. When arranging ends, the room comes back,
  turned as it was before.
- **What moves** is every thing on the user's desk top, bought or plain: the monitor, keyboard and mouse,
  the mouse pad, the lamp, books or plant, the mug (shown while arranging even when its owner holds it)
  and whatever else was bought, a second or third of a kind included, listed after its slot with its number
  (**Plant 2**).
- **Dragging** a thing with the mouse or a finger moves it along the desk top: the pointer's ray meets the
  plane of the desk top in the seat's own frame, so a seat on the far side works the same, and the thing
  keeps the offset at which it was taken. Its outline, turned, stays inside the person's desk top (1.7 by
  0.8) with 2 cm to spare, and its middle never passes the server's limits; a thing too big for the room
  left stands in the middle of where it could be.
- **Turning**: the wheel over a thing (15° a notch, down turns it clockwise seen from above), Q and E, or
  **Turn left** and **Turn right** in the panel.
- **Keys**: the arrows move the chosen thing 2 cm (10 cm with Shift) along the desk's axis that looks
  closest to the arrow on screen; Tab and Shift+Tab choose the next and the previous thing while the focus
  is not on one of the panel's own controls; Escape cancels.
- **Highlight**: a white ring on the desk around the thing under the pointer, a yellow one around the
  chosen thing.
- **The mat.** A thing whose middle lies on the outline of the mouse pad or desk mat, as that is placed
  and turned, stands on the mat (4 mm higher); everything else stands on the desk. At the standard places
  that is the mouse, and on a desk mat the keyboard too. The rule is the same at build time and while
  arranging (`buildDesk`'s `settle`), so every app draws a desk the same way.
- **The panel** lists the things on the desk to choose from, the two turn buttons, **Reset to the
  standard places** (a copy has none, so it stays where it stands), beside each thing the user owns a button
  that takes it off the desk (Delete does the same), below them what they own that is not on it, to put on
  (both at once, whatever is saved after), **Cancel**, **Save** and a hint on the gestures; nothing is laid over the room
  but its usual hint, which says what a drag and the wheel do while arranging. **Save** is on only while
  the desk differs from what the server keeps, and sends only the slots away from their standard place,
  rounded to a millimetre and a thousandth of a radian; a saved place of a slot that has nothing on the
  desk now is sent again as it was. What was saved stands on the user's desk at once and on everyone's
  at their next presence. **Cancel**, Escape, leaving the Shop tab and leaving the page put the desk back
  as the server keeps it. A connection lost for a while ends nothing (Save then says the office is not
  connected); the office turned off ends arranging.
