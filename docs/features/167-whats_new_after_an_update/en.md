# What's new after an update

After AI Bridge updated itself, a card above your name at the foot of the sidebar leads to what is new
in that version: the release notes of the update, in a small window. Before that those notes were on the releases
page and nowhere in the app, so most of what a version added went unnoticed.

## What you see

While a newer version is on offer, the card names it and has **Install and restart**. It shows how far
the download is, or what the install waits for, and its X puts it away for that version. With the
sidebar hidden, or a drawer in a narrow window, the same offer is a line at the top of the page.

After the update the card says **Updated to 0.40.0**. **See what's new** opens **What's new in AI
Bridge 0.40.0**: the day it was published and the notes, with their lists and bold lead-ins. **Got it** closes it;
**Open the guide** closes it and takes you to the [Guide](../166-guide/en.md), where each thing the
app can do has a button that leads to it.

The card stays until you open the notes or close it, in any window. The notes no longer open by
themselves, so an update that installed while you were away does not stand in front of your work.

## Reading it again

For as long as that version is the one you run:

- the user menu at the foot of the session rail has **What's new in this version**, and so has the
  command palette (Ctrl+K);
- the Guide page has a **What's new in 0.40.0** button beside its search box.

They are there only when there are notes to show.

## Where the notes come from

They are the notes the update feed carried for the version you installed, the same text as on the
releases page. The app keeps them on this computer as soon as it learns of the update, and
the new version finds them there. Nothing is asked of any server to show them, so the window works
offline.

The notes are written in Turkish. Those of the versions before 0.42.1 were in English.

They are drawn as plain text with lists, headings, bold, italic and code. A link in the notes
stays text: nothing in them can be followed, fetched or run.

## When nothing is shown

- **The first update that brings this feature.** The version you update from does not keep notes
  yet, so this version starts without any. From the next update on it works.
- **An installer you ran by hand**, rather than **Install and restart** in the app: there was no
  feed to take the notes from.
- **An update whose release had no notes.**
- **A skipped version.** The feed describes only the version it offers, so after an update from
  0.38 to 0.40 you see the notes of 0.40. Earlier ones are on the releases page.
- **A build without an update feed.**
