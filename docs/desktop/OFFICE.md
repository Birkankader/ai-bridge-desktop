# The Office: who is at their desk, and a token leaderboard

User decision, 2026-12-08 (Turkish, paraphrased): every AI Bridge user of the office shows up in one
2.5D room. Someone whose app is open sits at their desk and works; someone whose app is closed sleeps
with their head on the desk. A token leaderboard says who spends the most, but only the server shows
names: users see the others as `***` and their own row in clear. The feature is on by default, the user
is told about it once, and it can be turned off. The server runs on a machine in the office and its
address is built into the app. The leaderboard is for fun and is updated once a day. Everyone's identity
is their operating-system login, which the user called settled ("herkesin kimliği belli").

## The pieces

| Piece | Where | What it does |
|------|------|------|
| Office server | `desktop/crates/ai-bridge-office-server` (binary `ai-bridge-office-server`) | Keeps who is in the room, their state, their daily token totals and the daily leaderboard snapshot. Masks the leaderboard per caller. Serves an admin page with names |
| Core client | `desktop/crates/ai-bridge-core/src/office/` | Counts this install's tokens per local day, sends presence every few seconds, keeps the last room and leaderboard for the windows |
| Office page | `webview/src/pages/OfficePage/` (`/office`) | The room, drawn with Three.js, and the leaderboard |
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

## The server

```
ai-bridge-office-server [--listen 0.0.0.0:7420] [--data ./office-data] [--admin-password-file <file>]
```

`AI_BRIDGE_OFFICE_LISTEN`, `AI_BRIDGE_OFFICE_DATA` and `AI_BRIDGE_OFFICE_ADMIN_PASSWORD` do the same. It
needs no root: a user-level process on a port above 1024. Its data is one JSON file, `office.json` in the
data folder, written atomically at most every few seconds and at shutdown. A file it cannot read stops the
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
  `OFFICE_CHANGED` pushes it to every window when it changes.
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
every computer. Long desks of up to six pairs of seats each fill the room in rows.

- `working`: upright, typing, the monitor lit with lines of code.
- `idle`: leaning back, a mug in hand, the monitor dimmed.
- `offline`: head on folded arms, slow breathing, rising `z`s, the monitor off.

The light theme is daytime, the dark theme evening with desk lamps and a warm light over each desk. With
reduced motion or low-resource mode the room is drawn still. It draws at most 30 frames a second and stops
while the page or the window is hidden. The camera pans and zooms (drag, wheel) and does not turn; the
user's own chair has a ring and their name tag is yellow. A computer that cannot draw WebGL gets a
sentence instead, and the list beside it still shows everyone.
