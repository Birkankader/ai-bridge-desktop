# When a window stops answering

A user left AI Bridge working, the computer went to sleep, and after it woke the app was found
frozen. The logs sent with the report could not say why: the app logged nothing about sleep, about
its own window thread or about the web view's processes, and the files of that night
(`desktop.log`, the current `webview.log`) were not among the copies. This change makes the next
freeze readable from `desktop.log`, and recovers by itself from the one case it can.

## What the app does now

- **A page whose process ended is loaded again.** Each window's page runs in a WebView2 process of
  its own. When that process ends (a crash, the system ending it, out of memory), WebView2 does not
  start it again: the window keeps its last picture and answers nothing. The app now hears of it
  and loads the page again, so the window comes back on the same chat. A turn that was running goes
  on in the core meanwhile.
- **A hung page is logged, not reloaded.** When WebView2 says the page stopped answering the user,
  the app writes a line and leaves it: the page may only be busy, and a reload sent to a hung
  process does not reach a new one.
- **Sleep and wake are in the log** (Windows), so a freeze can be placed before or after the wake.
- **A stuck window thread is in the log.** The thread that draws every window and carries every
  message is asked to answer every five seconds. After ten seconds without an answer the log says
  so once, and when it answers again it says how long it took. Time asleep does not count.

The lines and what they mean are listed in [logging.md](../../../logging.md#when-the-app-froze).

## Not yet

- The freeze that started this is not explained: the files that would explain it were not in the
  report. Send `desktop.log` and `webview.log` from `%USERPROFILE%\.ai-bridge\logs` the next time.
- A window whose whole WebView2 browser process ended is only logged; it has to be closed and
  opened again (or the app restarted).
- A hung page is not ended by the app.
