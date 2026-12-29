# The Office: your colleagues at their desks, and a token leaderboard

AI Bridge has a small office room. Everyone who uses AI Bridge with the same office server sits at a
desk in it: a cute low-poly figure that types while its owner's agent is working, leans back with a mug
while the app is open, and sleeps with its head on the desk once its owner has closed the app. Beside the
room is a leaderboard of who spent the most tokens, counted once a day, and a shop where the tokens you
spent become things for your desk or for the office. Say something to the room and it shows as a speech
bubble over your figure for a few seconds; click a window, the water cooler or a plant and your figure
walks there to look outside, drink or water it.

Last updated 2026-12-29. The cats, the **My things** tab and the emoji are in
[The Office: two cats, my things, clothes for men and emoji](../244-office_cats_and_my_things/en.md). Which tokens count, the office's admin and the admin's own things are in
[The Office: fair play, an admin who can step in, and an admin's own things](../214-office_fair_play_and_admin/en.md).

## Open it

- Click **Office** in the session rail, under New chat.
- Or press the command palette's key and choose **Open the office**.

The page needs no project. Drag to move around the room, drag with the right mouse button to turn it, and
scroll to zoom. The two arrows in the room's lower corner turn the room a step at a time, and the button
beside them puts the view back as it was at first. However you turn it, the walls on your side are left out,
so you always see inside. A coloured dot over each person shows their state. Point at someone or their desk to
see their name; it also shows while they say something in the office's chat. Keep the pointer on the dot to see
since when they have been working, around or asleep. Your own chair has a yellow ring and your dot stands on yellow.

| In the room | Means |
|---|---|
| Typing, code on the screen, a green dot | The person's built-in agent is running a turn |
| Typing, a blue dot, **At the computer** in the list | No agent is running, but the person used their computer in the last two minutes |
| Leaning back with a mug | AI Bridge is open, nothing is running, and the computer has gone unused for a few minutes |
| Up and walking around | The same: someone who is around stretches their legs now and then |
| Asleep, `z`s rising | AI Bridge has not been seen for 45 seconds |
| An empty chair, **Away · 12 min** over it | Nobody has used the person's computer for ten minutes, or its screen is locked |
| **In a meeting · until 14:30** after the name | The person's Outlook calendar shows a meeting now; **Out of office** the same for time off |

A working agent comes first: someone whose agent is running a turn is shown working, meeting or not.
Someone in a meeting stays at their desk, since a call at the desk is a meeting too, and takes no walks
until their computer goes unused; then their chair is empty and the tag over it still says until when the
meeting runs. The list beside the room says the same. Whether you are at the computer or away comes from
Windows, and the calendar from classic Outlook while it is open (the new Outlook cannot be asked); turn
them off in Settings if you would rather not share them (see **Turn it off**). On your own screen your
figure is at the computer while you share this, since you are looking at the room.

Everyone keeps their own seat. The first time you come in you get the first empty seat, and it stays
yours: when someone new arrives they take an empty seat, and nobody else moves. While you are in the
room, asleep included, nobody else gets your seat. Once you turn the office off, or have not been seen for
30 days, your seat stays empty for you until a newcomer needs it; then you get the first empty seat when
you come back.

Someone who is around, and nothing more, gets up about once a minute, walks along the aisles to the water cooler, the
bookshelf, a window or just somewhere in the room, looks around with their mug for a few seconds and walks
back to their chair. Everyone sees the same walk at the same moment: when and where a person walks
follows from who they are and when they became idle, and every computer goes by the office server's clock,
not its own. When their agent starts working they head straight back to their desk. Your own figure stays
at your desk on your screen while the Shop or Figure tab shows it up close; back on the Office tab it
joins in again from its next walk.

The light theme shows the room by day, the dark theme in the evening with the lamps on. The sun or moon
button in the room's lower corner shows it the other way, and this computer keeps your choice. With
reduced motion or low-resource mode the room stands still, and a line in its corner says why. **Play
anyway** there makes the room move on this computer whatever the setting says; **Keep still** stops it
again.

## Do something in the room

Click a window, the water cooler or one of the big plants in the corners, and a small menu opens there:

| Click | Choose | Your figure |
|---|---|---|
| A window | **Look outside** | walks to the window and looks out with its hands behind its back for a few seconds |
| The water cooler | **Drink water** | fills a paper cup at the cooler and drinks |
| A plant | **Water the plant** | tips a watering can over it |
| A bowl of the cats | **Fill the food bowl** or **Fill the water bowl** | fills it, and the cats come |

Your figure gets up, walks along the aisles, does it and walks back to sit down, whatever it was doing.
Everyone in the office sees it, at the same moment, and you see theirs. The pointer turns into a hand over
what you can click. Choosing another one while your figure is still out waits until it is back. At most
four in half a minute; the menu says when the office is not connected, and a plant bought for the office
can be watered too. Your figure does not walk into the things in the lounge: with a sofa under the window,
it looks out from in front of the sofa.

While the Desk side of the shop or the Figure tab shows your desk up close, your figure stays in its
chair on your screen, as it does instead of a walk; choosing something to do from there takes you back to
the Office tab first.

## The leaderboard

The leaderboard ranks everyone by the tokens their built-in agent used (input and output), for the last
whole day, the last 7 days and the last 30 days. The office server counts it once a day.

- You see your own row with your name. Every other row is only a place and a number: the server leaves
  the names out before the list reaches anyone's app.
- Only the person who runs the office server sees the names, on the server's own page.
- Chats on Claude Code, OpenCode or DeepSeek, and the `aib` command, are not counted.

## The desk shop

Open the **Shop** tab beside the room and choose **Desk**. The tokens your built-in agent uses for what
you ask at your computer go into your wallet
([which ones count](../214-office_fair_play_and_admin/en.md#which-tokens-count)), and you spend them on things for your desk: monitors (a retro tube, an ultrawide, two or three side by side),
keyboards, mice and mouse pads, lamps (a lava lamp, a neon sign), plants, drinks, speakers and
headphones, a rubber duck, a cat, a trophy, a laptop and more, over seventy things in all. Everyone in the office
sees your desk as you set it.

- **Your wallet** shows the tokens you can spend, how many you earned and how many you spent. Tokens of
  the last 31 days count; usage older than that does not go in. Tokens are the office's game money only:
  spending them costs nothing and changes nothing outside the office.
- **Try before you buy.** Choose an item and it stands on your own desk in the room while the camera
  comes close, until you choose something else. Nobody else sees it until you buy it.
- **Buying** takes two clicks: **Buy for … tokens**, then **Buy**, which says how many tokens stay. The
  item is yours and goes on your desk at once: in its usual place, or in a free spot when another of its
  kind already stands there.
- **Your things stay yours.** Put an item you own back on your desk with **Put on the desk**, or take it
  off with **Take off the desk**; nothing is sold back. Turning the office off and on again keeps your
  wallet and your things.
- The list at the top narrows the shop to monitors, lamps, plants and so on.
- What you own is also on the **My things** tab, where you put it on or take it off without the shop.

The shop needs an office server that has one, and a connection to it. Prices are set by whoever runs the
office server.

## Things for the office

The **Office** side of the **Shop** tab sells things for everyone: a bean bag, an armchair, a sofa, a
hanging egg chair, a monstera, a ficus, a palm, rugs, a coffee table, a café table with chairs, a coffee cart, a whiteboard, a bookcase, a floor lamp, an arc lamp, an
aquarium, a jukebox, a foosball table and an arcade machine. They stand among the desks or in the lounge,
a carpeted corner beside the desks with a window of its own; the lounge appears once something stands in it.

- **Place, then buy.** Choose a thing and it stands in a free spot among the desks with a yellow ring,
  while the camera turns to it. Drag it where you want it, or choose **Lounge** in the panel. Turn it with
  the wheel, Q and E or the buttons in the panel, or move it with the arrow keys (Shift for bigger
  steps). **Buy for … tokens** buys it right there; **Cancel** or Escape leaves it in the shop.
- **Yours to move.** Your things are listed above the shop with **Move** and **Put away**, and a thing you
  put away with **Place**. Clicking your own thing in the room offers **Move** and **Put away** too.
  Clicking someone else's thing says who bought it. Everyone can [carry a thing to another
  place](../227-office_walking/en.md) while they walk around, unless the office's admin turned that off; only you can
  put yours away.
- You can have up to 10 things in the office, put away ones included, and the office holds 60 at most.
  You can buy the same thing more than once.
- Everyone sees what stands in the office within a moment. The aquarium's fish swim, the jukebox and the
  arcade machine blink, and the lamps light up in the evening.

## Arrange your desk

Everything on your desk starts in its usual place. To put things where you like them, press **Arrange my
desk** on the **Desk** side of the **Shop** or the **My things** tab. The camera turns to the front of your desk, wherever your
seat faces, and shows your desk alone: the rest of the room steps away until you are done, so things can
go only on your desk top. Every thing on it can be moved: what you bought and what every desk starts with,
such as the plain monitor, keyboard, mouse and mug.

- **Drag** a thing along the desk with the mouse. It stays on your part of the desk.
- **Turn** it with the mouse wheel while the pointer is over it, with **Q** and **E**, or with **Turn
  left** and **Turn right** beside the room.
- **With the keys**: choose a thing with **Tab** (or click its name beside the room), move it with the
  arrow keys, a bigger step with **Shift**.
- **Take off, put on**: the button beside a thing's name, or **Delete**, takes it off the desk, and what you own that is
  not on the desk is listed below to put on. Both happen at once, whether you save or cancel.
- The thing under the pointer has a white ring, the chosen one a yellow ring.
- A thing whose middle stands on your mouse pad or desk mat sits on top of it, like the mouse does.

Press **Save** and everyone in the office sees your desk as you arranged it. **Cancel** (or **Esc**), or
leaving the Shop tab, puts everything back as it was; **Reset to the standard places** puts every thing
back in its usual place, which you can then save. While you arrange, the room does not pan or zoom: the
mouse is for your things. The arrows in the room's lower corner turn the view around your desk, and the
button beside them brings you back in front of it. When you are done, the room comes back as you left it. Arranging needs an office server that keeps arrangements; an older one shows no
**Arrange my desk**.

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

## Say something to the room

Type into the bar at the bottom of the room and press Enter. Everyone in the office sees your line as a
speech bubble over your figure, and you see theirs over their figures. A bubble stays for 6 to 15 seconds,
longer for a longer line, and then fades; a new line from the same person replaces their bubble. Escape
clears the bar.

- The face beside **Send** opens the emoji.
- A line is up to 280 characters; the bar counts down near the end.
- Missed something? The speech bubble button at the start of the bar opens the recent messages: who said
  what and when, the last half hour of it, including what was said before you opened the app. While the
  list is closed, the button counts the new ones. It stays open or closed as you left it.
- While the Office page is not in front of you, the **Office** row in the session rail counts the messages
  you have not seen. When someone writes `@` and your name (your login, your name, or just your first name,
  as in `@Birkan`), you also get a notification from Windows.
- Messages live in memory only. The office server forgets every line after half an hour, and AI Bridge
  forgets them when it closes or when you turn the office off; neither writes one down.
- At most five lines in ten seconds. A line the server does not take stays in the bar with the reason, so
  you can send it again.
- The bar is turned off, with the reason in it, while the office is off or not connected, or when the
  office server is older than chat.
- It works from a phone or another computer paired with AI Bridge too.

## What is sent

While the office is on, AI Bridge sends the office server, every 15 seconds:

- your login name and the name Windows shows for you,
- whether your agent is working,
- the app's version,
- how many tokens your built-in agent used on each of the last 31 days, less what a scheduled task used
  and, unless the office's admin lets it count, what was used while the computer went unused for half an hour (the app leaves those out by itself,
  from the idle time it reads on your computer, and sends nothing about when you were away),
- unless you turned it off, whether you used the computer in the last two minutes, or are away from it
  (how long ago it was last used, once that is ten minutes or the screen is locked), and whether your
  calendar shows a meeting or time out of office now, with when it ends. Only that much: never which
  program you used or what you typed.

For the calendar AI Bridge asks classic Outlook, only while it is already open, every ten minutes, for the
start, the end and whether each item of the next twelve hours is busy or out of office, and keeps those
on this computer in memory. **What a meeting is about, where it is and who is in it is never read or
sent.** The office server keeps these in memory only, never on disk.

When you buy something or put something on or off your desk, the item's name goes to the office server
too, when you save your figure, what you chose for it, and when you save your arranged desk, where each
thing you moved stands. When you buy, move or put away a thing for the office, its name and where it stands
go too, and when you send your figure to a window, the cooler or a plant, what it does there; the office
server keeps that for a minute and a half and never writes it down. A line you say in the office goes to the office server, which shows it to
everyone in the room and forgets it after half an hour.

What came to the office later sends what it needs: a gift and who it is for, the song or the match you
start, what you write on a whiteboard, what you do with the snow and the lamps, and where your figure is
while you [walk around](../227-office_walking/en.md).

Nothing else: none of your chats with an agent, no prompt, project, file or model name. When you close the app nothing more is sent,
so after 45 seconds the server shows you asleep.

## Turn it off

The office is on unless you turn it off. The first time the app finds an office server, a notice says so
once. To turn it off, or to use another server, press **Office settings** on the Office page, or open
**Settings › Jira, Bitbucket & Office**:

- **Join the office**: the switch. Turned off, the app tells the server to forget this computer's seat and
  token totals; turned on again, it sends them again. Your shop wallet and your things are kept, and
  no token is counted twice.
- **Show my status**: on unless you turn it off. Turned off, AI
  Bridge neither looks at how long the computer has been unused nor asks Outlook, and your desk shows
  only whether your agent works.
- **Office server**: the server's address, such as `http://office-pc:7420`. Leave it empty to use the
  address built into this version.

## When something is wrong

- **No office server yet**: this version has no built-in address and you set none. Ask who runs the
  office server for its address and put it in **Office server**.
- **You have a new computer and the office still shows you as you last were on the old one**: the address you
  typed is kept on each computer, so the new one may have none. Open the Office page there; if it says there is
  no office server yet, put the address in **Office server**. You are the same person as long as you sign in to
  Windows with the same user name: your seat, wallet and things come along by themselves. With another user
  name you are someone new to the office. If the Office page says the office is off, turn it on there: a computer
  that left the office is forgotten, and the office goes back to your old one.
- **The office server cannot be reached**: the server is down or the address is wrong. The app keeps
  trying, a little less often each time (at most every two minutes), and the room keeps the last people
  it heard about.
- **The room does not move**: Windows has its animation effects off (Settings › Accessibility › Visual
  effects › Animation effects, often off on remote and virtual desktops), or low-resource mode is on
  (Settings › Appearance). The line in the room's corner says which. Turn the setting back on, or press
  **Play anyway**.
- **The room is not drawn**: the computer cannot draw 3D (WebGL). The list beside the room still shows
  everyone, and the shop still sells, without pictures.
- **The shop says the office server has no shop yet**: the office server is older than the shop. Ask
  whoever runs it to update it.
- **The Figure tab says the office server does not keep looks yet**: the office server is older than
  looks. Ask whoever runs it to update it.
- **"You do not have enough tokens for that yet"**: the item costs more than your wallet holds. The shop
  says how many more you need.
- **The bar says the office server cannot show messages yet**: the office server is older than chat. Ask
  whoever runs it to update it.
- **The Office side of the shop says the server does not sell things for the office yet**, or a click in
  the room says the server **cannot show that yet**: the office server is older than these. Ask whoever runs
  it to update it.
- **"The office's admin lets only the one who bought a thing move it"**: that thing is someone else's, and the admin
  turned carrying other people's things off.
- **"One thing at a time"**: you sent your figure somewhere four times in half a minute. Wait a moment.
- **Nobody is ever shown at the computer, away or in a meeting**: the office server is older than these, and quietly
  leaves them out. Ask whoever runs it to update it. Someone whose meeting does not show may use the new
  Outlook, have classic Outlook closed, or have turned the switch off.
- **People change seats when someone arrives**: the office server is older than seats; the app then seats
  everyone in the order of their login names. Ask whoever runs it to update it: the first time the new
  server starts, it keeps everyone where they sit now.

## Run an office server

One person runs the office server for everyone, on an x86-64 Linux machine the others can reach. It
needs no administrator. Log in to that machine as yourself and run:

```
curl -fsSL https://github.com/Birkankader/ai-bridge-releases/releases/download/office-server/install-office-server.sh | bash
```

It downloads the newest office server into `~/ai-bridge-office`, checks it, starts it on port 7420 and
adds two lines to your crontab, so it starts again when the machine restarts and comes back within a
minute if it stops. At the end it prints the address to put in **Office server** on every computer, the
admin page and its password, which it shows only this once: the server keeps only a salted hash of it in
`~/ai-bridge-office/admin-password`. The admin pages, where you make yourself the office's admin and step
in on anyone, are described in
[fair play and the admin](../214-office_fair_play_and_admin/en.md#for-whoever-runs-the-office-server).

- **Update**: run the same command again. Your settings, the wallets, desks and looks stay; if the new
  version does not start, the old one runs again.
- **Another port**: `... | bash -s -- --port 7500`. It is remembered for the next update.
- **A server you started by hand before**: stop it, then run the command with
  `bash -s -- --data <its data folder>` to keep its office.
- **Start, stop, see the log**: `~/ai-bridge-office/office-server.sh status`, `stop`, `start`,
  `restart` or `log`.
- **Remove**: `... | bash -s -- --uninstall`. The office's data and the password stay; add `--purge` to
  remove them too.
- **A machine without internet**: download `ai-bridge-office-server-<version>-linux-x64` and its
  `.sha256` from the release `office-server-v<version>`, copy both and the installer over, and run
  `bash install-office-server.sh --from ai-bridge-office-server-<version>-linux-x64`.

What it cannot do for you: if the other computers cannot reach the address, the machine's firewall must
let the port in, and that needs an administrator. If your account may not use crontab, the installer
says so, and after a restart of the machine you start the server yourself.

[docs/desktop/OFFICE.md](../../desktop/OFFICE.md) describes the server, its options, its admin page and
everything the installer does.
