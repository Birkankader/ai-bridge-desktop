# The Office: play foosball

The foosball table you can buy for the **Office** can be played on: against the computer, or live against a
colleague at their own computer. A game takes one coin, the same coin the
[music box](../222-office_music_box/en.md) takes.

## Start a game

You need a foosball table in the Office (**Shop › Office › Foosball table**; one is enough for everyone) and a coin.

1. Click the table in the room and choose **Play**.
2. Buy a coin if you have none.
3. Against the computer: choose **Easy**, **Medium** or **Hard** and click **Play**.
   With a colleague: click **Invite** beside their name. Clicking their figure in the room and choosing
   **Invite to foosball** gets you to the same list.

Your colleague sees the invitation on whichever page of AI Bridge they have open, and as a notification of the
computer when the Office is not in front of them. They have a minute to accept. Your coin is only played once they
do; if they decline or do not answer, you keep it. The one who is invited pays nothing.

## Play

You always attack to the right. The first to five goals wins.

| | Mouse | Keyboard |
|------|------|------|
| Slide all your rods | Move the mouse up and down | `↑` `↓` or `W` `S` |
| Lift your players back | Hold the left button | Hold `Space` |
| Kick | Let go of it (a short click kicks too) | Let go of it |

A ball your own side shoots from behind passes your players by itself: they lift out of its way.

`Esc` asks whether you want to leave. Against the computer the game waits meanwhile; against a colleague it goes on.
If you leave, the coin is spent, and against a colleague they win. The speaker button turns the game's sounds off on
your computer.

If the connection to your colleague is lost, the game stands until they are back. After 15 seconds without a word
from one side, the other one wins.

## Watch

While someone plays, their figures walk to the table and stand at it, and everyone sees the ball and the rods move on
the table in the room. The score is in the room's upper corner. One game runs at a time on a table; with a second
table in the Office two can.

**This week's winners**, in the table's window, counts wins against colleagues in the last seven days. Games
against the computer do not count.

## When a game cannot start

- **They are in another match now**: one match a person at a time.
- **They are not at their desk now**: their AI Bridge is closed.
- **You just invited several people**: at most five invitations in two minutes.
- Someone the admin has muted cannot invite anyone or start a game.
- **Foosball cannot be played on this office server yet**: the office server has to be updated.

## For whoever runs the office

Open **Langırt** (`/admin/foosball`) on the admin pages. There you turn the game on or off, and choose **who gets a
share of the coins**: a person, and how much of each coin's price, 25% unless you change it. Every time someone plays
a coin, that share goes to that person's wallet at once, to spend in the shop; it does not count as their usage on the
leaderboard. Until you choose someone, nobody gets a share. The person's own coins bring them nothing. Everyone sees
who gets the share in the table's window.

Coins can be bought while either the music box or foosball is on. The price of a coin is the music box's.

A restart of the office server ends the games being played, and their coins are not given back.

Both players need a version of AI Bridge with foosball, and so does the office server. The full protocol is in
[OFFICE.md](../../desktop/OFFICE.md#foosball-v1foosball).
