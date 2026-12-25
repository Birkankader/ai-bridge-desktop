# The Office: a visitor, clothes to wear, things among the desks, and New Year

The office gets livelier. On the days its admin chooses a visitor walks the aisles, stopping behind
people's chairs to look at their screens. The shop sells clothes, football kits included, that your
figure wears for everyone to see. Things bought for the office no longer have to stand in the lounge:
they can stand among the desks too. And from mid-December to early January the office celebrates New
Year: it snows outside, a tree stands in the corner, everyone wears a Santa hat and the visitor
comes as Santa Claus.

Last updated 2026-12-15. This needs a new office server and a new version of the app; an office server
from before keeps working with the new app, without the visitor, the clothes, the season or things among
the desks.

## A visitor in the office

Whoever runs the office sets the visitor on the server's admin pages: **Kurallar ve şifre › Ofis teması,
ziyaretçi ve hediyeler** (`/admin/settings`). There they write the name that shows over the visitor's
figure, tick the days of the week (Tuesday and Thursday at first) and set the hours (9:00 to 18:00 at
first, on the office server's own clock). The name starts as **Hoca**; change it to the name your office
knows. Leave the name empty and no visitor comes.

During those hours the visitor walks the office's walkways, a man in a light-blue shirt and dark
trousers. Every forty seconds or so he moves on: he stands behind someone's chair and looks at their
screen, goes to the water cooler or the bookshelf, or looks out of a window. Like everyone else's walks,
his follow the office server's clock, so every computer shows him at the same place at the same moment.
The Office tab says **Hoca is visiting the office until 18:00.** while he is there.

The visitor is not a person of the office: he has no desk, no wallet and no place on the leaderboard, and
he never reads anything of yours. The room only draws him.

## Clothes to wear

The Shop has a third side, **Clothes**, beside Office and Desk. Your figure wears one top, one scarf
and one hat at a time, and everyone in the office sees what you wear. A piece you click is tried on your
own figure in the room first; buy it, then take it off or put it on again whenever you like. What you
bought stays yours when you take it off.

| Kind | What there is | Tokens |
|------|------|------|
| Tops | dress shirt, hoodie, Hawaiian shirt, Christmas sweater, leather jacket, the Türkiye national jersey, the Fenerbahçe, Galatasaray and Beşiktaş jerseys, a suit and tie, a tuxedo | 40M to 400M |
| Scarves | wool, Türkiye, Fenerbahçe, Galatasaray, Beşiktaş | 30M to 90M |
| Hats | cap, beret, fedora, cowboy hat, top hat | 35M to 300M |

They cost more than the things for a desk: a club's jersey is 180 million tokens, a tuxedo 400 million.
A crown stays a crown: an admin who wears one keeps it over any hat. The clothes from the shop are
drawn over the colours you chose on the Figure tab, so the shirt colour you picked shows again once you
take a top off. When the office's admin resets your look on the admin pages, the clothes come off too;
they stay yours.

## Things among the desks

When you place something you bought for the office, the place panel now asks where it stands:
**Among the desks**, where it starts, or **Lounge**. Among the desks it may stand on the free floor along
the walls and, once the first thing stands there, on a strip of floor in front of the last row that the
room grows for it. It never stands on a desk, a chair, a walkway, the way into the lounge or the corner kept for the New
Year tree: dragged there, it moves to the nearest free spot. Drag a thing to the left of the lounge to
bring it among the desks, or switch with the panel's buttons.

Where a thing stands among the desks is kept from the room's back wall and its left wall, so it stays
where you put it when people come and the room grows. If a place is no longer free (a row of desks was
added there), the thing stands at the nearest free spot, the same one on every computer. Everyone can
[carry it to another place](../227-office_walking/en.md); only the one who bought it can put it away. A plant among the desks can be watered like one in
the lounge: your figure walks to the nearest walkway beside it. A whiteboard is
[written on for everyone](../227-office_walking/en.md#the-whiteboard).

## New Year

From 15 December to 6 January, on the office server's calendar, the office celebrates New Year:

- It snows outside, and the office stands in a garden where you build
  [snowmen](../232-office_kitchen_and_garden/en.md#new-year).
- A tree with blinking lights, a star and a present for everyone stands in the front corner on the right, and
  garlands and a sign that counts the days hang on the walls.
- Everyone wears a Santa hat over whatever they wear. You can take yours off on the **Figure** tab.
- The visitor comes as Santa Claus, in a red suit with a white beard.

The admin can turn the season off, or keep New Year on all year, on the same admin page (**Tema**:
Otomatik, Kapalı, Yılbaşı). The room changes for everyone at the same moment. With reduced motion or
low-resource mode the snow stands still with the rest of the room.

## For whoever runs the office server

Update the office server ([installing and updating](../../desktop/OFFICE.md#installing-the-server));
an older server sends none of the above, and the new app simply draws none of it. The theme and the
visitor are saved in the server's `office.json` under `scene`. What people bought to wear is in the
same place as the things for their desks.

Related: [The Office](../209-office/en.md), [fair play and the admin](../214-office_fair_play_and_admin/en.md).
