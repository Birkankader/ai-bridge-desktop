# Updates install themselves while AI Bridge is idle

Until now a new version waited for a click on **Install and restart**, and many copies stayed on an old version for weeks because the banner was dismissed or never noticed. Now AI Bridge installs the update by itself once nobody is using it and nothing is running, restarts, and opens your windows where they were.

The offer still appears as soon as an update is found, and **Install and restart** still installs it at once. Its text now says that the update will install by itself when AI Bridge is idle. It is a card above your name in the sidebar, and a banner at the top of the page while the sidebar is hidden; "the banner" below means either.

## When it installs

AI Bridge counts as idle when both of these are true:

- **Nobody has used it for 15 minutes.** Using it means a key, a click, a mouse move, the wheel or a touch in any AI Bridge window, or on a [paired device](../116-access_from_another_device/en.md).
- **Nothing has run for 15 minutes.** This covers:
  - a reply, or a message waiting in a queue
  - a Claude Code update, a harness install, an MCP sign-in, a rewind, or an MCP setting being saved
  - a background task, of an external agent or of the built-in agent
  - a pull request review the app is making
  - a program running in a shell of the terminal panel (a shell waiting at its prompt does not count)

The 15 minutes count from the last of these, so a long reply that ends while you are away still gets its quiet quarter of an hour before the restart.

An automatic install never stops a background task. **Install anyway** on the banner is the only way to give background tasks up, and you have to click it.

## While it downloads

The banner shows the download as it does for a click. If you come back, or work starts, before the installer takes over, the install gives way without a message. The banner goes back to its offer, and AI Bridge tries again after the next quiet 15 minutes.

If an automatic install fails (a broken download, or a signature that does not match), the banner says why and keeps its button. AI Bridge waits an hour before it tries by itself again.

## After the restart

- Every window comes back with its page, size and place, as after a normal quit.
- Windows that were minimized come back minimized, so an update that happens while you are away does not cover your screen. This applies only right after an update restart; a normal start shows every window.
- Drafts and attachments in a composer are kept, as they always were.
- Shells in the terminal panel are not brought back. An automatic install never happens while a program runs in one, so only a shell waiting at its prompt is lost.

## Checking for updates

While automatic installs are on, AI Bridge also checks for a new version every 4 hours, so a copy that runs for days still finds one. **Check for updates on start** still decides whether it checks shortly after it starts.

## Turning it off

Turn off **Settings › Updates & about › Install updates automatically**. Then nothing is installed until you click **Install and restart**, as before. The setting is global, so a project's settings cannot change it. It is on by default.

Dismissing the banner hides it for that version, but the update still installs when AI Bridge is idle. To keep the version you have, turn the setting off.

A build without an update feed has nothing to install, and the setting changes nothing there.

## Also changed

Background processes of the built-in agent now count as background tasks for **Install and restart** too. The banner says how many will be stopped and offers **Install anyway**, as it already did for an external agent's background tasks.
