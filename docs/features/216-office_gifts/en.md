# The Office: send someone a tea

You can now send a colleague a treat in the office. Click their figure and pick **Tea**, or ayran,
Turkish coffee, lemonade, a latte, salep, a simit, a slice of cake or baklava. A small robot carries it
to their desk and sets it down beside the keyboard. Your colleague drinks or eats it a sip at a time:
they lift it, take a sip, put it down and get on with their work, then take another a little later. When
it is finished the same robot comes back for the empties. Everyone in the office sees the same robot and
the same sips at the same moment.

Gifts are paid for with the tokens your built-in agent earned, like everything in the shop.

Last updated 2026-12-15. Gifts need a new office server and a new version of the app. An office server
from before keeps working with the new app, but without gifts.

## Sending a gift

1. Open the **Office** page from the session rail.
2. Click a colleague's figure. A menu opens over it, **Send … a gift**, with the gifts and their prices,
   drinks first and then something to eat.
3. Pick one. A note says **On its way to …** and names the gift.

| Gift | Price | Enjoyed for |
|------|------|------|
| Tea | 1M tokens | 3 minutes |
| Ayran | 1M tokens | 2 minutes |
| Turkish coffee | 1.5M tokens | 2½ minutes |
| Lemonade | 1.5M tokens | 2½ minutes |
| Simit | 1.5M tokens | 3 minutes |
| Latte | 2M tokens | 4 minutes |
| Salep | 2M tokens | 3 minutes 20 seconds |
| Slice of cake | 3M tokens | 3 minutes |
| Baklava | 4M tokens | 3 minutes 20 seconds |

The prices are the office server's own; an admin who changes the server's prices changes these too.

A gift that reaches you shows a note with the name of the person who sent it. Clicking your own figure
does nothing: you cannot send yourself a gift.

## What you see

- **The robot.** Robots wait on a glowing pad beside the [kitchen](../232-office_kitchen_and_garden/en.md#the-kitchen).
  A robot takes the gift off the counter, rolls along the walkways to the desk, stops beside the chair on your colleague's right, slides its tray
  out over the desk and sets the gift down. Each gift has a robot of its own, so two gifts to two desks go
  out at the same time.
- **The sips.** While the gift is on the desk your colleague stays in their chair, and one who was up and
  walking comes back to it. They take three to ten sips, depending on how long the gift lasts, with a
  pause after each. The glass empties sip by sip, the simit gets smaller bite by bite, the slice of cake
  shrinks forkful by forkful. A drink is tipped toward the mouth; a forkful is not.
- **The empties.** When the gift is finished the same robot comes back, takes the empty glass or plate
  onto its tray, rolls back to the kitchen and puts it on the counter.

A colleague who steps away, or is in the middle of something else in the room, skips their sips until they
are back; the gift goes on as planned either way.

## Who can get a gift, and how many

A gift goes only to someone sitting at their desk now: someone in the room and not shown away from their
computer. Someone whose agent is working counts as at their desk, whatever their computer says. The menu
dims a gift with the reason when it cannot go:

- **… is not at their desk now.** Your colleague is away or not in the office.
- **Your last gift to … is not finished yet.** You have one gift to a person at a time. Wait until the
  robot has collected the empties.
- **… already has as many gifts as a desk takes.** One desk takes at most three gifts at a time.
- **You need … tokens for this.** Your balance is below the price.

Gifts to one desk come one after another, never two at once: a gift sent while another is on the desk
waits until the robot has taken the first one's empties.

To keep gifts friendly, the office server also limits how many you send. You can send at most three in
ten minutes and fifteen in a day. A gift that is refused costs nothing. Someone the admin has muted in the
chat cannot send gifts either.

## For whoever runs the office

Gifts are on by default. To turn them off, open the server's admin pages and go to **Kurallar ve şifre ›
Ofis teması, ziyaretçi ve hediyeler** (`/admin/settings`). Clear **Hediyeler** and save. With gifts off
nobody can send one, and the robots and their pad leave the room.

Gift items are not in the list of things the admin can give someone, and nobody can buy one for
themselves: a gift is only ever sent.

## Details

- The office server keeps a gift until the robot has collected the empties. For a day it also keeps when
  each person sent one, to count the limits. It keeps nothing else about gifts.
- Everyone in the office sees who sent a gift to whom, as they see the robot carry it.
- The full protocol (`POST /v1/gift`, the presence answer's `gifts`) is in
  [OFFICE.md](../../desktop/OFFICE.md#post-v1gift).
- Earlier changes to the office are in
  [The Office: a visitor, clothes to wear, things among the desks, and New Year](../215-office_visitor_clothes_and_new_year/en.md).
