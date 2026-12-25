# What's new after an update

The first time AI Bridge starts after it updated itself, it shows what is new in that version: the
release notes of the update, once, in a small window. Until now those notes were on the releases
page and nowhere in the app, so most of what a version added went unnoticed.

## What you see

After **Install and restart**, the new version opens with **What's new in AI Bridge 0.40.0**: the
day it was published and the notes, with their lists and bold lead-ins. **Got it** closes it;
**Open the guide** closes it and takes you to the [Guide](../166-guide/en.md), where each thing the
app can do has a button that leads to it.

It is shown once. With several windows open, the first one shows it and the others stay quiet.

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

If another dialog is open when the app starts, the window does not open over it. The notes stay
unread and are shown at the next start; the user menu and the Guide's button have them in the
meantime.
