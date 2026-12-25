# The Office: a music box

A music box now stands in the Office, between the bookshelf and the water cooler. Buy a coin, pick a song,
and it plays for everyone who has AI Bridge open. While a song plays the box lights up, its record turns
and notes rise from it.

## Playing a song

1. Open the **Office** page and click the music box. A small menu opens over it.
2. Click **Buy a coin**. A coin costs tokens, and one coin plays one song.
3. Click **Play music** and pick a song. It starts after about three seconds, or after the songs already
   waiting, for everyone at the same moment.

The **Office** tab beside the room also has a **Play music** button that opens the same list.

## Your own volume

While a song plays, its name and who put it on show in the side panel, on every tab. The slider
under it changes the volume on your computer only. The speaker button turns the music off on your computer:
the player is then not loaded at all. Both are remembered.

Music plays on every page of AI Bridge and goes on while the app is open, also when you minimize it. Outside the
Office page the song is at the foot of the sidebar, with the same slider and speaker button; click its name to
open the Office. Once you turn the music off, the card stays away from the next song on, and you turn the music
on again on the Office page. If you open AI Bridge in the middle of a song, you hear it from where everyone else
is. With two windows open, one of them plays. On a phone or another paired device, music plays only while the
Office page is open there.

Version 0.90.0 played music only on the Office page. Before 0.92.0 a song could reach the others up to
12 seconds late; for it to reach everyone at once, both the app and the office server have to be 0.92.0 or
newer. YouTube may show an advertisement before a song: whoever gets one hears it instead of the song, and then
joins the song where everyone else is.

## Limits

- At most six songs play or wait at a time, two of them yours.
- A song that plays or waits cannot be put on again until it is over.
- Someone the admin has muted cannot buy a coin or put a song on.

A song that is refused costs no coin.

## When a song does not play

- **YouTube does not let this song play here.** The song's owner does not allow it at this address. This can
  happen on a phone or another computer that opens the app by a number address. **Open on YouTube** opens it
  in your browser.
- **The song has not started on this computer.** Your browser waits for a click before it plays sound, or a
  media key paused the music. Click **Start**; you hear it from where everyone else is.
- **YouTube could not be reached from this computer.** Check the internet connection of your computer.

## For whoever runs the office

The office server needs no internet: it only says which song plays and since when. Each person's app plays it
from YouTube, so YouTube sees that computer's address and the song, as for any video on a web page.

The box is on by default. To turn it off, open the admin pages, go to **Kurallar ve şifre**
(`/admin/settings`), clear **Müzik kutusu** and save. The song stops, the box leaves the room, and whoever had
a song waiting gets the coin back.

To choose the songs, open **Müzik kutusu** (`/admin/music`) on the admin pages:

1. Paste the song's YouTube link and type its name, its artist and its length as the video shows it (`3:45`).
   The server has no internet, so it cannot look them up.
2. Click **Kaydet**. The song is in everyone's list within seconds.
3. Try it once in the Office: some videos may be played only on YouTube itself.

**Düzenle** beside a song puts it into the form, and saving the same link changes it. **Sil** takes a song
out: if it plays it stops for everyone, and if it waits its coin goes back. The box holds up to 100 songs.
**Standart listeye dön** brings back the list that came with the server.

The price of a coin is part of the office server
(`desktop/crates/ai-bridge-office-server/src/songs.json`). The box appears once the office server is updated.

The full protocol is in [OFFICE.md](../../desktop/OFFICE.md#post-v1musiccoin-and-post-v1musicplay).
