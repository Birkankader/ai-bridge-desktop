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

## The pieces

| Piece | Where | What it does |
|------|------|------|
| Office server | `desktop/crates/ai-bridge-office-server` (binary `ai-bridge-office-server`) | Keeps who is in the room, their state, their daily token totals, the daily leaderboard snapshot, and each person's wallet, desk and look. Masks the leaderboard per caller. Sells the desk shop's items. Serves an admin page with names |
| Core client | `desktop/crates/ai-bridge-core/src/office/` | Counts this install's tokens per local day, sends presence every few seconds, keeps the last room, leaderboard, shop and look for the windows, and passes a purchase, a change of the desk or of the look on |
| Office page | `webview/src/pages/OfficePage/` (`/office`) | The room, drawn with Three.js, the leaderboard, the desk shop and the figure editor |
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
and the trousers) are sent the same way, and everyone in the office sees them.

Never sent: chat text, prompts, file or project names, models, endpoints, keys.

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
    { "id": "bkader", "name": "Birkan Kader", "state": "working", "since": 1765189000000, "you": true },
    { "id": "ayilmaz", "name": "Ayşe Yılmaz", "state": "offline", "since": 1765100000000 }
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
  than looks sends no `look` and the page offers no figure editor. A server started again from an older
  binary reads the same `office.json` but drops the wallets and looks it does not know, and the next save
  writes the file without them: do not go back to an older server after people have bought things or
  chosen a look.

## The server

```
ai-bridge-office-server [--listen 0.0.0.0:7420] [--data ./office-data] [--admin-password-file <file>] [--price-percent 100]
```

`AI_BRIDGE_OFFICE_LISTEN`, `AI_BRIDGE_OFFICE_DATA`, `AI_BRIDGE_OFFICE_ADMIN_PASSWORD` and
`AI_BRIDGE_OFFICE_PRICE_PERCENT` do the same. It
needs no root: a user-level process on a port above 1024. Its data is one JSON file, `office.json` in the
data folder (`wallets` among it: per person `earned`, `spent`, the `credited` days, `owned` and
`equipped`; and `looks`: per person their choices), written atomically at most every few seconds and at shutdown. A file it cannot read stops the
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
  it away). The view's `shop` and `look` are the server's, as it sent them.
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

The light theme is daytime, the dark theme evening with desk lamps and a warm light over each desk. With
reduced motion or low-resource mode the room is drawn still. It draws at most 30 frames a second and stops
while the page or the window is hidden. The camera pans and zooms (drag, wheel) and does not turn; the
user's own chair has a ring and their name tag is yellow. A computer that cannot draw WebGL gets a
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
