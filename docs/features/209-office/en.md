# The Office: your colleagues at their desks, and a token leaderboard

AI Bridge has a small office room. Everyone who uses AI Bridge with the same office server sits at a
desk in it: a cute low-poly figure that types while its owner's agent is working, leans back with a mug
while the app is open, and sleeps with its head on the desk once its owner has closed the app. Beside the
room is a leaderboard of who spent the most tokens, counted once a day, and a shop where the tokens you
spent become things for your desk.

Last updated 2026-12-09.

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

## The desk shop

Open the **Shop** tab beside the room. Every token your built-in agent uses goes into your wallet, and you
spend it on things for your desk: monitors (a retro tube, an ultrawide, two or three side by side),
keyboards, mice and mouse pads, lamps (a lava lamp, a neon sign), plants, drinks, speakers and
headphones, a rubber duck, a cat, a trophy, a laptop and more, forty things in all. Everyone in the office
sees your desk as you set it.

- **Your wallet** shows the tokens you can spend, how many you earned and how many you spent. Tokens of
  the last 31 days count; usage older than that does not go in. Tokens are the office's game money only:
  spending them costs nothing and changes nothing outside the office.
- **Try before you buy.** Choose an item and it stands on your own desk in the room while the camera
  comes close, until you choose something else. Nobody else sees it until you buy it.
- **Buying** takes two clicks: **Buy for … tokens**, then **Buy**, which says how many tokens stay. The
  item is yours and goes on your desk at once, in place of what stood there.
- **Your things stay yours.** Put an item you own back on your desk with **Put on the desk**, or take it
  off with **Take off the desk**; nothing is sold back. Turning the office off and on again keeps your
  wallet and your things.
- The categories above the list narrow it to monitors, lamps, plants and so on.

The shop needs an office server that has one, and a connection to it. Prices are set by whoever runs the
office server.

## Your figure

Until you choose otherwise, your figure in the room takes its skin, hair and clothes from your login name.
Open the **Figure** tab beside the room to choose them yourself:

- **Type**: woman (a little narrower, with lashes and lips), man (a little broader, with brows) or
  neutral.
- **Skin**, **Hair** (short, bob, bun, ponytail, curly, long, spiky, a beanie or bald) and **Hair colour**.
- **Beard** for a man: none, stubble, a full beard or a moustache.
- **Glasses** (none, round or square) and **Headphones**.
- **Top** and **Trousers**: their colours.

What you pick shows at once on your own figure in the room, while the camera comes close to your desk,
and on a picture of your figure from the front at the top of the tab. Nobody else sees it until you press
**Save**; then everyone in the office sees your figure as you set it. **Surprise me** picks everything at
random for the type you chose, and **Back to my automatic look** takes your choice away. Your desk, chair
and mug keep their colours.

The Figure tab needs an office server that keeps looks, and a connection to it.

## What is sent

While the office is on, AI Bridge sends the office server, every 15 seconds:

- your login name and the name Windows shows for you,
- whether your agent is working,
- the app's version,
- how many tokens your built-in agent used on each of the last 31 days.

When you buy something or put something on or off your desk, the item's name goes to the office server
too, and when you save your figure, what you chose for it.

Nothing else: no chat, prompt, project, file or model name. When you close the app nothing more is sent,
so after 45 seconds the server shows you asleep.

## Turn it off

The office is on unless you turn it off. The first time the app finds an office server, a notice says so
once. To turn it off, or to use another server, open **Settings › Devices & system**:

- **Office**: the switch. Turned off, the app tells the server to forget this computer's seat and
  token totals; turned on again, it sends them again. Your shop wallet and your things are kept, and
  no token is counted twice.
- **Office server**: the server's address, such as `http://office-pc:7420`. Leave it empty to use the
  address built into this version.

## When something is wrong

- **No office server yet**: this version has no built-in address and you set none. Ask who runs the
  office server for its address and put it in **Office server**.
- **The office server cannot be reached**: the server is down or the address is wrong. The app keeps
  trying, a little less often each time (at most every two minutes), and the room keeps the last people
  it heard about.
- **The room is not drawn**: the computer cannot draw 3D (WebGL). The list beside the room still shows
  everyone, and the shop still sells, without pictures.
- **The shop says the office server has no shop yet**: the office server is older than the shop. Ask
  whoever runs it to update it.
- **The Figure tab says the office server does not keep looks yet**: the office server is older than
  looks. Ask whoever runs it to update it.
- **"You do not have enough tokens for that yet"**: the item costs more than your wallet holds. The shop
  says how many more you need.

For the people who run the server, [docs/desktop/OFFICE.md](../../desktop/OFFICE.md) describes the
server, its options and its admin page.
