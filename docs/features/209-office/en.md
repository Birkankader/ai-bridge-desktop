# The Office: your colleagues at their desks, and a token leaderboard

AI Bridge has a small office room. Everyone who uses AI Bridge with the same office server sits at a
desk in it: a cute low-poly figure that types while its owner's agent is working, leans back with a mug
while the app is open, and sleeps with its head on the desk once its owner has closed the app. Beside the
room is a leaderboard of who spent the most tokens, counted once a day.

Last updated 2026-12-08.

## Open it

- Click **Office** in the session rail, under New chat.
- Or press the command palette's key and choose **Open the office**.

The page needs no project. Drag to move around the room and scroll to zoom; the button in the room's lower
corner puts the view back. Hover a name tag to see since when that person has been working, around or
asleep. Your own chair has a yellow ring and your name tag is yellow.

| In the room | Means |
|---|---|
| Typing, code on the screen | The person's built-in agent is running a turn |
| Leaning back with a mug | AI Bridge is open, nothing is running |
| Asleep, `z`s rising | AI Bridge has not been seen for 45 seconds |

The light theme shows the room by day, the dark theme in the evening with the lamps on. With reduced
motion or low-resource mode the room stands still.

## The leaderboard

The leaderboard ranks everyone by the tokens their built-in agent used (input and output), for the last
whole day, the last 7 days and the last 30 days. The office server counts it once a day.

- You see your own row with your name. Every other row is only a place and a number: the server leaves
  the names out before the list reaches anyone's app.
- Only the person who runs the office server sees the names, on the server's own page.
- Chats on Claude Code, OpenCode or DeepSeek, and the `aib` command, are not counted.

## What is sent

While the office is on, AI Bridge sends the office server, every 15 seconds:

- your login name and the name Windows shows for you,
- whether your agent is working,
- the app's version,
- how many tokens your built-in agent used on each of the last 31 days.

Nothing else: no chat, prompt, project, file or model name. When you close the app nothing more is sent,
so after 45 seconds the server shows you asleep.

## Turn it off

The office is on unless you turn it off. The first time the app finds an office server, a notice says so
once. To turn it off, or to use another server, open **Settings › Devices & system**:

- **Office**: the switch. Turned off, the app tells the server to forget this computer's desk and
  token totals; turned on again, it sends them again.
- **Office server**: the server's address, such as `http://office-pc:7420`. Leave it empty to use the
  address built into this version.

## When something is wrong

- **No office server yet**: this version has no built-in address and you set none. Ask who runs the
  office server for its address and put it in **Office server**.
- **The office server cannot be reached**: the server is down or the address is wrong. The app keeps
  trying, a little less often each time (at most every two minutes), and the room keeps the last people
  it heard about.
- **The room is not drawn**: the computer cannot draw 3D (WebGL). The list beside the room still shows
  everyone.

For the people who run the server, [docs/desktop/OFFICE.md](../../desktop/OFFICE.md) describes the
server, its options and its admin page.
