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

## The pieces

| Piece | Where | What it does |
|------|------|------|
| Office server | `desktop/crates/ai-bridge-office-server` (binary `ai-bridge-office-server`) | Keeps who is in the room, their state, their daily token totals, the daily leaderboard snapshot, and each person's wallet, desk, look and arrangement of their desk. Masks the leaderboard per caller. Sells the desk shop's items. Passes chat lines between the people in the room, in memory only. Serves an admin page with names |
| Core client | `desktop/crates/ai-bridge-core/src/office/` | Counts this install's tokens per local day, sends presence every few seconds, keeps the last room, leaderboard, shop, look and arrangement for the windows, and passes a purchase, a change of the desk, of the look or of where things stand on the desk on; sends the user's chat lines and, while an Office page is open, waits for the others' |
| Office page | `webview/src/pages/OfficePage/` (`/office`) | The room, drawn with Three.js, the leaderboard, the desk shop with arranging one's own desk, the figure editor and the chat bar with its bubbles |
| Notice | `webview/src/pages/OfficePage/OfficeNotice.tsx` | Tells the user once that the office is on and what it sends |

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
  agent's provider reported, every purpose included).

When the user buys something in the shop or puts something on or off their desk, the item's id (or
the slot's name) is sent with the login name and the install id. When the user saves how their figure
looks, the choices (build, skin, hair and its colour, beard, glasses, headphones, the colours of the top
and the trousers) are sent the same way, and everyone in the office sees them. When the user saves where
the things on their desk stand, the place of each slot they moved (two numbers on the desk top and a
turn) is sent the same way, and everyone sees their desk so.

When the user says something in the office's chat, that line is sent with the login name and the install
id, and everyone in the room sees it over the user's figure. The server keeps it in memory for two minutes
at most, so that a client that comes back for it finds it, and never writes it to disk or a log; the app
keeps none of it either. While an Office page is open the app asks the server for what the others say.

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
  "usage": { "2026-12-08": { "input": 120345, "output": 8812 } }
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

### The shop's answer

`shop`, in the presence answer and in every answer of the two shop requests:

```json
{
  "items": [ { "id": "monitor.dual", "slot": "monitor", "price": 90000000 } ],
  "wallet": { "earned": 48000000, "spent": 3000000, "balance": 45000000 },
  "owned": [ "mousepad.basic" ],
  "equipped": { "mousepad": "mousepad.basic" },
  "creditDays": 31
}
```

- `items`: everything the server sells, in its order. `id` is `<slot>.<name>`, `price` is in tokens at this
  server (after `--price-percent`).
- `wallet`: the caller's tokens. `earned` is every token ever credited, `spent` what purchases took,
  `balance` what is left to spend.
- `owned`: the items the caller bought. `equipped`: per slot, the owned item on their desk.
- `creditDays`: how many days back usage is credited (below).

### `POST /v1/shop/buy`

`{ "protocol": 1, "user": "bkader", "install": "…", "item": "lamp.lava" }` → `200 { "protocol": 1,
"shop": { … } }`. Takes the price from the wallet, adds the item to `owned` and puts it on the desk in its
slot, replacing what was there (which stays owned).

### `POST /v1/shop/equip`

`{ "protocol": 1, "user": "bkader", "install": "…", "slot": "lamp", "item": "lamp.lava" }` → `200`, as
above. Puts an owned item on the desk; `"item": null` (or no `item`) takes the slot's item off. Nothing is
sold back.

`item` and `slot` are 1 to 48 characters of lower-case letters, digits and `.`; anything else is `400`. A
request the shop says no to is `{ "protocol": 1, "error": "<reason>", "code": "<code>" }`:

| `code` | Status | When |
|------|------|------|
| `unknownInstall` | 403 | The server does not know the install: it has sent no presence yet, or it left |
| `unknownItem` | 404 | The server does not sell that id |
| `unknownSlot` | 404 | No item of the server is in that slot |
| `wrongSlot` | 409 | The item goes in another slot |
| `owned` | 409 | The item was bought before |
| `notOwned` | 409 | Equipping an item the caller has not bought |
| `notEnough` | 409 | The balance is less than the price |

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

### `POST /v1/chat`

`{ "protocol": 1, "user": "bkader", "install": "…", "text": "kahve?" }` → `200 { "protocol": 1,
"message": { "id": 1765190000123, "user": "bkader", "text": "kahve?", "at": 1765190000456 } }`, the
message as everyone gets it. `text` is trimmed and must then be one line of 1 to 280 characters (counted
as Unicode characters, not bytes) without control characters; anything else is `400`. A server that does
not know the install answers `403` with `unknownInstall`; a person who sent five lines within the last ten
seconds gets `429` with `tooFast`. `at` is the server's clock in milliseconds.

### `POST /v1/chat/wait`

`{ "protocol": 1, "user": "bkader", "install": "…", "after": 1765190000122 }` →
`200 { "protocol": 1, "messages": [ … ], "newest": 1765190000123 }`. A long poll: it answers at once with
the messages whose `id` is greater than `after`, oldest first, or, when there are none, holds the request
up to 25 seconds and answers with what came meanwhile, or an empty list. `newest` is always the newest id
the server has given. `after: null` (or none) answers at once with no messages and the newest id, so a
client that starts learns where the room is without being sent what was said before it came. An `after`
greater than the newest id (the server started again with its clock behind) is answered at once too, and
the client goes on from `newest`. The same `403 unknownInstall` as above; while 256 waits are held the
server answers `503` with `busy`.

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
answers `403` with `unknownInstall`, as the shop does; a slot no item of the server is in is `404`
`unknownSlot`.

An arrangement says, per slot, where the thing in that slot stands on its owner's part of the desk, in the
seat's own frame: the middle of the desk top is the origin, `x` runs along the desk, `z` toward the person,
and `turn` is radians about the vertical, anticlockwise seen from above (three.js's `rotation.y`). A seat
on the far side of a desk is that frame turned by π, so the numbers mean the same at every seat. The desk
top of one person is 1.7 wide and 0.8 deep, so the server takes at most 16 slots, each named as a shop
slot is (1 to 48 lower-case letters, digits and `.`), each named once, with `x` from -0.85 to 0.85, `z`
from -0.4 to 0.4 and `turn` from -π to π, all finite numbers; anything else is `400`. Other fields of a
place are not kept. A slot the arrangement does not name stands in the app's standard place, and the
place of a slot belongs to whatever item is in it, the plain one included.

### `POST /v1/leave`

`{ "protocol": 1, "user": "bkader", "install": "…" }` → `200 { "protocol": 1 }`. Forgets the install's
presence and totals.

### `GET /v1/health`

`200 { "protocol": 1, "ok": true, "version": "<server version>" }`.

### Admin: `GET /`, `GET /admin.json`

The page with names: the room, today's totals so far, and the three periods unmasked, live. Allowed when
the request comes from the server machine itself (a loopback peer) and no admin password is set, or with
HTTP Basic auth (any user name, the admin password) when one is set. A server behind a reverse proxy on
the same machine sees every request as loopback, so such a server must set a password.

The admin page also shows each person's balance (with what they spent on hover) and how many items they
own.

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
  drink, sound, ornament, gadget) and forty items, from a 2-million-token coffee to a 150-million-token row
  of three monitors, chosen for someone whose built-in agent uses about 10 million tokens on a busy day.
  `--price-percent` scales every price (100 means as listed; 50 halves them, 200 doubles them; 1 to 10000,
  never below one token).
- **Trust.** Like the rest of the office, the shop believes what a client says about its usage. It is for
  fun; nothing is worth cheating for.
- **Older servers.** A server older than the shop sends no `shop` and the page shows no shop; one older
  than looks sends no `look` and the page offers no figure editor; one older than arranging sends no
  `arrangement` and the Shop tab offers no **Arrange my desk**. A server started again from an older
  binary reads the same `office.json` but drops the wallets, looks, arrangements and seats it does not
  know, and the next save writes the file without them: do not go back to an older server after people
  have bought things, chosen a look or arranged their desk. One older than seats sends no `seat`, and the
  app seats everyone in the order of their ids, so a newcomer can move others.

## Chat

A line someone types shows as a speech bubble over their figure, for everyone in the room, and is gone a
few seconds later. Nothing of it is kept.

- **On the server.** Chat lives in memory only (`ai-bridge-office-server/src/chat.rs`): never in
  `office.json`, and its text never in a log. It keeps the newest 100 messages and none older than two
  minutes, only so that a client between two waits misses nothing; a restart forgets them all. Five lines
  per person in ten seconds at most. A wait holds one of the server's 1024 connections for up to 25
  seconds and the server holds at most 256 at once, plenty for an office of a few dozen people with a
  window or two each. Hyper's header timeout covers only reading a request's head and the body timeout
  only its body, so neither cuts a held wait.
- **In the app.** The core (`ai-bridge-core/src/office/chat.rs`) runs one loop for the whole app that asks
  `/v1/chat/wait` again as soon as it answers, only while some window holds a lease, the office is on and
  connected and has an address. Each answer that has messages goes to every window as `OFFICE_CHAT`,
  exactly as the server sent them. A failure waits 2 seconds, then 4, 8 and 16, at most 30; a server
  without chat is asked again after a minute. When the office moves to another server the loop starts
  again from that server's newest line. Nothing is written to disk.
- **Leases.** An open Office page sends `WATCH_OFFICE_CHAT { watching: true }` when it opens and every 20
  seconds while it is in view, and `{ watching: false }` when it is hidden or closed. A lease lapses 45
  seconds after its last renewal, so a window that died stops the loop too. Leases are per connection, so a
  paired device holds its own.

## The server

```
ai-bridge-office-server [--listen 0.0.0.0:7420] [--data ./office-data] [--admin-password-file <file>] [--price-percent 100]
```

`AI_BRIDGE_OFFICE_LISTEN`, `AI_BRIDGE_OFFICE_DATA`, `AI_BRIDGE_OFFICE_ADMIN_PASSWORD` and
`AI_BRIDGE_OFFICE_PRICE_PERCENT` do the same. It
needs no root: a user-level process on a port above 1024. Its data is one JSON file, `office.json` in the
data folder (`wallets` among it: per person `earned`, `spent`, the `credited` days, `owned` and
`equipped`; `looks`: per person their choices; `arrangements`: per person, per slot its place `x`,
`z`, `turn`; and `seats`: per person their seat; a file without `looks` or `arrangements` reads as none,
and one without `seats` seats everyone listed at start in the order of their ids, as clients drew the room
before), written atomically at most every few seconds and at shutdown. A file it cannot read stops the
start with the reason (it never starts empty over it). Days are the server machine's local calendar.

The leaderboard snapshot is made when the server's date changes (checked every minute) and at start when
it is missing or old.

Build for a Linux server: `bash ./scripts/build.sh office-server-build` (a static musl binary, built in
Docker with Rust 1.88, written to `desktop/target/office-server-linux/`). For a local try:
`bash ./scripts/build.sh office-server-dev -- --listen 127.0.0.1:7420`. `--version` prints the version.

## The client in the app

- Files: `~/.ai-bridge/office.json` (`enabled`, absent means on; `url`, absent means the built-in
  address; `install`; `informedAt`) and `~/.ai-bridge/office-usage.json` (`schemaVersion` 1, `days`: per
  local date `input` and `output`, the newest 40 days). Both global, never read from a project.
- `office.json` that cannot be read means off with a notice in Settings, never rewritten until the user
  changes something. `office-usage.json` that cannot be read is kept as `office-usage.json.bad` and
  counting starts again.
- The built-in address is `office::BUILT_IN_URL`. While it is empty and the user has set none, nothing is
  sent and the page says there is no server.
- Messages: `GET_OFFICE` and `UPDATE_OFFICE { enabled?, url?, informed? }` answer the view;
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
- Chat messages: `SEND_OFFICE_CHAT { text }` sends one line (checked as the server checks it) and answers
  `{ message }`, the message as the server keeps it, which also goes to every window as `OFFICE_CHAT`; or
  `{ refused, reason }` when the server said no (`tooFast`, `unknownInstall`, and `noChat` when the server
  answered 404); it fails while the office is not connected. `WATCH_OFFICE_CHAT { watching }` is the lease
  (no answer). `OFFICE_CHAT { messages }` pushes what was said; the same message can come twice (once when
  it is accepted, once from the wait), and the page shows it once by its `id`. The view's `chat` is
  `unknown` until the server is asked, then `available` or `unsupported`. A paired device may send both:
  neither opens anything on the computer.
- Tokens are counted where the provider reports them (`native::provider`), so the built-in agent's chats,
  child tasks, titles, summaries and the app's own pull request reviews all count. Claude Code, OpenCode
  and DeepSeek chats do not, and neither does `aib`, which is another process.
- The page is `/office` (`OfficePage`), a global page like the Board: the **Office** row under New chat in
  the session rail, and **Open the office** in the command palette. The room fills it; beside it are the
  connection, how many are working, around and asleep, the user's own tokens today, the leaderboard (Day,
  Week, Month) and everyone in a list, which is also what a screen reader reads.
- The notice (`OfficeNoticeHost`, in the app shell) is shown once, at the first start that has an office
  server address: it says the office is on and what is sent. Any of its buttons records `informedAt`, so
  every window closes it and it never comes back. Turning the office on or off in Settings records it too.
- Settings › Devices & system has **Office** (the switch) and **Office server** (the user's own address,
  saved when the field is left; empty means the built-in one).

## The room

Three.js with an orthographic camera at an isometric angle, low-poly and soft: pastel colours, rounded
shapes, soft shadows. Each person has a desk segment in their own colour, a chair, a monitor and a
character whose skin, hair, shirt and desk colour follow from their id, so everyone keeps their look on
every computer, until they choose one: then their figure wears their `look` and the desk, chair and mug
keep the colours of their id. A woman's figure is a little narrower, with lashes and lips; a man's a little
broader, with brows and the beard he chose; a neutral one is neither. Long desks of up to six pairs of
seats each fill the room in rows.

- `working`: upright, typing, the monitor lit with lines of code.
- `idle`: leaning back, a mug in hand, the monitor dimmed.
- `offline`: head on folded arms, slow breathing, rising `z`s, the monitor off.

Everyone sits at their `seat` (`seatNumbers` in `room/layout.ts`): seats go two by two across a desk,
six pairs to a desk, then the next row, and an empty seat is a bare desk top.

A person who is around gets up now and then (`room/wander.ts`): the figure stands up beside its chair,
walks the aisles to a spot (the water cooler, the bookshelf, the back walkway to look out of the windows,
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

The light theme is daytime, the dark theme evening with desk lamps and a warm light over each desk. With
reduced motion (on Windows, Settings › Accessibility › Visual effects › Animation effects off, or
"Adjust for best performance", common on remote and virtual desktops) or low-resource mode the room is
drawn still, and a line over it says which; its **Play anyway** animates the room on this computer only
(`aibridge:officeMotion` = `play` in localStorage) and **Keep still** takes that back. It draws at most 30
frames a second and stops while the page or the window is hidden. The camera pans and zooms (drag, wheel)
and turns around the room: a drag with the right mouse button, or the two turn buttons beside the reset
button in the room's lower corner, 45° a press, gliding unless the room is still (`room/view.ts` holds the
view's maths). It always looks down at the same angle. The room has four walls, and the ones between the
camera and the room are left out with what hangs on them, so the room is always seen cut open toward the
viewer, whichever way it is turned; at first that is the front and the right wall, as before. The reset
button puts back the first view, turned as at first. The user's own chair has a ring and their name tag is
yellow. A computer that cannot draw WebGL gets a
sentence instead, and the list beside it still shows everyone.

Each desk is drawn from its owner's `desk`: every slot that holds an item this app knows shows that item
(`room/items.ts`, one builder per catalog id) in the slot's place (`room/desk.ts`), and every other slot
shows what a desk starts with (a plain monitor, keyboard and mouse, a mug, and a lamp, books or a plant
from the person's look). An id this version does not know is drawn as the plain thing, so a newer server
breaks no older app. Screens follow the person's state like the plain monitor; RGB gear cycles its
colours, a lava lamp's blobs rise and a desk clock tells the time. The Shop tab beside the room draws a
picture of each item once with the same models, tries a chosen item on the user's own desk while the
camera comes close to it, buys after a second click and puts owned items on or off the desk. The Figure
tab (`LookPanel`) changes the user's own figure in the room at once, with a picture of it from the front
(`room/portrait.ts`, drawn once a change), and only the user sees it until they save; **Surprise me**
picks at random for the chosen build, and **Back to my automatic look** takes the saved look away.

A bar over the bottom of the room says something to everyone: Enter sends, Escape clears, a counter shows
from 240 characters, and while the office is off, not connected or its server has no chat it is turned off
with the reason. A line the server refuses stays in the box with the reason over it. Each line shows as a
bubble over the speaker's figure, above the name tag (`room/bubbles.ts`), for 6 seconds and 60 ms a
character, at most 15, and then fades; a new line from the same person replaces the bubble and starts its
time again, so bubbles never pile up over the neighbours. A line from someone who is not in the room is
not shown. The bubble hangs from the figure, so it goes where the figure goes and moves to a new figure
when the look changes. Its text is set as text, never as markup. Drawn still, a bubble shows and goes
without fading. The user's own line shows when the server accepts it, once.

### Arranging one's own desk

A desk is built with its owner's `arrangement` over the standard places (`PLACES` in `room/desk.ts`), and
a desk is built again when a place changes (`deskKey` includes the places). **Arrange my desk** in the Shop
tab, shown while the app is connected to a server that keeps arrangements, turns the side panel into the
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
  and whatever else was bought.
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
  standard places**, **Cancel**, **Save** and a hint on the gestures; nothing is laid over the room
  but its usual hint, which says what a drag and the wheel do while arranging. **Save** is on only while
  the desk differs from what the server keeps, and sends only the slots away from their standard place,
  rounded to a millimetre and a thousandth of a radian; a saved place of a slot that has nothing on the
  desk now is sent again as it was. What was saved stands on the user's desk at once and on everyone's
  at their next presence. **Cancel**, Escape, leaving the Shop tab and leaving the page put the desk back
  as the server keeps it. A connection lost for a while ends nothing (Save then says the office is not
  connected); the office turned off ends arranging.
