# The Office: fair play, an admin who can step in, and an admin's own things

The office's tokens were easy to farm: a scheduled task that asks the agent to print prime numbers all
day fills a wallet without anyone doing any work. The office now counts the tokens people spend at their
computer, a day has a ceiling, and whoever runs the office server is its admin: they see what looks off,
can step in on anyone, and wear a crown so that everyone knows who it is.

Last updated 2026-12-15. This needs a new office server and a new version of the app; an office server
from before keeps working with the new app, without the rules or the admin's things.

## Which tokens count

The Shop's wallet card says it in one line: **Counted today: 4.2M of 30M tokens**, with a bar. What goes
into your wallet and onto the leaderboard is what counted, not everything your agent used.

- **Scheduled tasks do not count.** A turn a scheduled message or a task of the Scheduled tasks page
  started adds nothing, and neither does the goal it sets or the tasks it hands to other agents. Write in
  that chat yourself and your message counts as any other.
- **A computer nobody is at does not count.** Once the computer has gone unused for half an hour (no key
  press, no mouse move), what the agent spends adds nothing until you are back. A long task you started
  counts for its first half hour without you. Whoever runs the office can turn this rule off for
  everyone; the wallet card's text then no longer mentions it. Until AI Bridge has heard from the office
  since it started, it keeps the rule.
- **A day has a ceiling.** Of one day, across all your computers, at most 30 million tokens count, unless
  whoever runs the office set another number or none. When you reach it the card says **You have reached
  the most tokens that count in one day. They count again tomorrow.**
- **An old app may count nothing.** The admin can name the oldest version of AI Bridge whose tokens count.
  If yours is older, the card says so, and your tokens count again once you update.

What did not count is not added later. Nothing changes for your chats, your provider's bill or anything
outside the office: tokens here were always the office's game money only.

For the second rule AI Bridge reads how long ago the computer was last used, on your computer, whether or
not you share your status with the office and while the office is off too. Nothing of it is sent: the
office server only gets smaller totals, never when you were away.

## When the admin stepped in

- **Your earning was stopped**: the wallet card says **An office admin has stopped your earning.** Your
  tokens do not count until they start it again. You keep what you have and can still spend it.
- **You were muted**: a line you send to the room is refused with **An office admin has muted you in the
  chat.**
- **The office was closed to you**: the Office page shows no room and says **An office admin has closed
  the office to you. It opens again when they open it.** AI Bridge asks again every two minutes, so you
  need not do anything when they do.
- Tokens, things on your desk and things you placed in the office can be given or taken by the admin, a
  day of yours can be struck out, and your figure or desk can be put back to the standard one.

## The office's admin

An admin has a small crown before their name, over their head in the room and in the list beside it.
Their Shop lists four things nobody else can have, for nothing, and their Figure tab has an **Office
admin** section:

- on the figure, a **golden crown** with a red velvet cap and jewels, and a red **royal cape** with an
  ermine collar;
- on the desk, a golden **ADMIN name plate**, a **ban hammer** on its stand and a jewelled **goblet**;
- in the lounge, a **server rack** with a crown on top.

Everyone sees them. The server refuses them to anyone else, whatever their app sends. These six are the
only things in the room modelled in Blender; the rest is put together in code.

## Drinks that are not for sale

A **small rakı** (the bottle, a glass of it on ice and a glass of water), a **small wine** (the bottle, a
poured glass and its cork) and a **beer in a Viking horn** (a small bottle and the horn on its stand) can stand on a desk, but no shop sells them, not even an admin's. The admin gives
them on the person's admin page with **Eşya ver** (`drink.raki`, `drink.wine`, `drink.vikingbeer`), or to everyone as a campaign's
freebie, and can take them back there. Whoever gets one finds it under **My things › Desk**; it is put on their
desk at once when no other drink stands there. It needs this version of both the office server and the app.

## For whoever runs the office server

Update the server as before (run the install command again). Then:

1. **Open the admin pages**: the address the installer printed, in a browser. They now ask for the admin
   password on a login page instead of the browser's own prompt, and log you out after 12 hours without
   use.
2. **Make yourself the admin.** On the first page, click your own name, then **Yönetici yap** (the admin
   pages are in Turkish). Your app shows the crown and the admin's things the next time it asks the
   server, within 15 seconds. It works for a login name the server has not seen yet, too.
3. **Deal with what was farmed before.** A person's page shows each of their days, what they reported and
   what counted. **Günleri tavana göre yeniden say** counts their days again by the ceiling, **Sil**
   strikes one day out, and **Bütün günlerini sil** all of them. You can also take tokens or things back.
   Until you do, days from before the update stay counted in full.
4. **Set the rules** on **Kurallar ve şifre**: the day's ceiling (30,000,000 at first; empty for none), the
   oldest app version whose tokens count, and a box, **Bilgisayar başında kimse yokken harcananlar da
   sayılsın**, that lets what is spent at a computer nobody is at count after all. Every app hears of the
   box the next time it asks the server, within 15 seconds, and the wallet card's text follows it. Once the office has updated AI Bridge, put that version there,
   so that nobody stays on an older app, which does not leave scheduled tasks out by itself.

The first page marks what looks off: someone whose tokens were not all counted in the last 7 days, someone
whose tokens grew in 16 or more different hours of one day, someone on an app older than you ask for. A
person's page shows the hours of the last days as a strip. The marks decide nothing; you do. Everything
you do is listed in a log on the first page.

### What you can do to a person

Give or take tokens; count their days again, strike a day or every day out, or count a struck-out day
again; stop their earning; hide them from the leaderboard; mute them in the chat; close the office to
them (it works on a login name the server has not seen yet, too); make them an admin or no longer one;
keep a note about them; give them any thing of the shop or take one away, with or without the tokens back;
clear their desk; reset their figure; take one of their things out of the office; empty their wallet; or
forget them altogether.

### The admin password

- The server no longer keeps the password. It keeps a salted hash of it (PBKDF2-HMAC-SHA256, 600,000
  rounds, a random salt), so someone who reads `~/ai-bridge-office/admin-password` or a backup of it
  cannot log in with what they find.
- **Updating from an older server**: the installer shows your password one last time, because the new
  server replaces it in the file with its hash at its first start. Note it down then.
- **Change it** on **Kurallar ve şifre**, with the current one (at least 8 characters). Everyone logged in is
  logged out.
- **Forgot it**: write a new password into `~/ai-bridge-office/admin-password` and run
  `~/ai-bridge-office/office-server.sh restart`. The server hashes it at that start.
- Five wrong passwords from one address in ten minutes make that address wait.
- The pages are still plain HTTP, as the rest of the office: the password crosses the office network in
  the clear when you log in. Open them from the server machine itself, or put the server behind a reverse
  proxy with TLS, if that matters on your network.

## Not done, and not checked

- No rule here is a proof. The office believes what an app says about its tokens, and someone who writes
  their own client can say anything up to the day's ceiling. The ceiling, the marks and the admin's hand
  are what stand against that.
- Someone who sits at their computer and has the agent do pointless work is not told apart from someone
  working; the ceiling limits what that is worth.
- Away from the computer is read from Windows. On Linux and macOS it cannot be read, so the second rule
  does not hold there.
- Chats with Claude Code, OpenCode, DeepSeek or Codex never counted, and neither does the console command
  `aib`.
- The admin's things were looked at as Blender renders and are covered by tests, but not yet looked at in
  the running app, and the admin pages were exercised by tests over HTTP, not by hand in a browser.

[docs/desktop/OFFICE.md](../../desktop/OFFICE.md) has the protocol, the rules as the server applies them
and every route of the admin pages.
