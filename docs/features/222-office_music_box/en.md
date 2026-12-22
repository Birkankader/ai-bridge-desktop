# The Office: a music box

A music box now stands in the Office, between the bookshelf and the water cooler. Buy a coin, pick a song,
and it plays for everyone who has the Office open. While a song plays the box lights up, its record turns
and notes rise from it.

## Playing a song

1. Open the **Office** page and click the music box. A small menu opens over it.
2. Click **Buy a coin**. A coin costs tokens, and one coin plays one song.
3. Click **Play music** and pick a song. It starts after about three seconds, or after the songs already
   waiting.

The **Office** tab beside the room also has a **Play music** button that opens the same list.

## Your own volume

While a song plays, its name and who put it on show in the side panel, on every tab. The slider
under it changes the volume on your computer only. The speaker button turns the music off on your computer:
the player is then not loaded at all. Both are remembered.

Music plays only while the Office page is open. If you open the page in the middle of a song, you hear it
from where everyone else is. With the Office open in two windows, one of them plays.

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

The box is on by default. To turn it off, open the admin pages, go to **Settings**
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
