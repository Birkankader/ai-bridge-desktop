# Access from another device

Use the app from a phone or a second computer on your own network, in a browser. The chat, the agent and every file stay on the computer running the app; the other device only shows it.

It is off by default. With it off there is no socket and no port, and nothing changes for anybody who never turns it on.

## Turning it on

Settings › Computer & remote access › Access from another device › **Manage**. Turn on **Let other devices connect**. It listens on `127.0.0.1` until you pick another address, and says that such an address opens only on this computer; a network address asks you a second time. Emptying the port field keeps the port you had, since a paired device reaches the computer at it. Then open the address it shows on the other device, press **Create pairing code** on the computer and type the code there.

`0.0.0.0` and `::` are refused: you pick one address, not every network the computer is on. **Host name** is for opening the app under a name, such as a Tailscale name, instead of the address.

No firewall rule is opened for you. On a network address Windows may ask whether to allow the app, and the answer is yours.

## What it exposes

A paired device can do everything a window can, including running commands on this computer through the agent. Pair only your own devices.

### A device that does not see file contents

**Hide file contents from this device**, above **Create pairing code**, is on until you turn it off. It is part of the code, so choose before you make one. A device paired this way can still run the app: it has every panel, writes to the agent, answers approval cards and sees which files changed and by how many lines.

The computer takes these out before anything is sent, so they are never on the network or on the device:

- the text of files and diffs, code blocks in replies, attachments, the canvas, notes and mail;
- what commands and tools print;
- the provider's own records;
- passwords, tokens and keys it recognizes in a message or a command.

Blocks (`▒▒░▓█▒▒`) stand where a line was. Two equal lines have equal blocks, so a diff still shows what changed place. The terminal and the search inside files work only on the computer, and a text with blocks in it cannot be saved from the device.

What to know:

- **The agent's own sentences are shown.** If it writes a value from a file into its reply, you read it on the device. Recognizing keys in a sentence is a help, not a guarantee.
- Chat messages, chat titles, file names, branch names, the commands themselves, the titles of Jira issues and the text of your `/` commands and skills are shown, code blocks in them hidden.
- Whoever holds the device can still tell the agent what to do, and ask it to say what a file holds.
- An approval card hides the text that is written into a file. Answer on the computer when you need to read it.
- Devices paired before this existed see everything. Remove one and pair it again to change what it sees.
- A version of the app from before this choice does not know it, and gives such a device everything.

**The connection is not encrypted.** On a network address, anyone who can see the traffic can read your chats and code, and can copy the device's key and act as that device. Use a private network such as Tailscale, which encrypts everything between your devices. Do not use this on public or shared Wi-Fi.

### Why no certificate

The other option was a self-signed certificate with a fingerprint on screen. It was not taken:

- Nobody compares a fingerprint on a phone. The browser's warning page teaches clicking through, and then the fingerprint protects nothing.
- It would add a private key to the user's folder and a certificate dependency to the app, to produce something that only looks encrypted to the person who skipped the warning.
- A private network encrypts everything, not only this app, and needs no certificate at all. It is also one setting away: `tailscale serve` in front of the port gives a real HTTPS address, and the page accepts that through **Host name**.

## The rules

- **Pairing.** The code is good for 5 minutes and one use, 8 characters from a 32-letter alphabet. Five wrong tries end it, and a wrong try makes the next one wait 1, 2, 4, then 8 seconds. Only one code exists at a time, and it lives in memory only.
- **The key.** A correct code is exchanged for a random key, shown to that device once. The computer keeps its SHA-256 and compares in constant time. After the exchange the key travels in a request header or the WebSocket's subprotocol list, never in a URL.
- **Devices.** Listed in Settings with when each was last used. **Remove** closes that device's socket at once and its key stops working; it needs a new code to return. A device cannot create codes, remove devices or change these settings. A change is saved first: if the file cannot be written, the device stays listed and keeps working, and Settings says the removal failed, so a restart cannot bring back a key you thought was gone. A pairing that cannot be saved leaves its code good for another try.
- **`Host` and `Origin`.** Every request must name this machine in `Host` (the address it listens on, or your **Host name**), against DNS rebinding. A request that states an `Origin` must come from this page, and a pairing or a socket must state one, against other sites reaching in.
- **What is refused.** What would happen on the computer's screen with nobody looking is answered with why not, and the page shows the reason: window controls, file and folder dialogs, export and import, opening files and folders, the desktop's browser, notifications, signing in through a browser, installing an update, sending a bug report (Outlook on the computer sends it and can stop there to ask). New tabs, chats, the review and web links open in the device's own browser instead. Approval cards work.
- **A dropped connection.** A phone going to sleep never ends a turn: the connection stays subscribed behind the turn. When the page returns it loads again and reads the chat from the source. It waits 10 minutes with nothing running before it is let go. A removed device's shells close at once; a turn it started runs to its end. A page that loads again, after a refresh or a dropped socket, ends the terminal shells its earlier page opened, as a window does when it reloads, so they no longer run unseen until the device reaches the limit of shells.

## Limits

- Files and folders from the computer cannot be attached from the device, since that needs a dialog on the computer. Images from the device can.
- The page reloads when its socket returns, so an unsent draft that the app does not otherwise keep can be lost.
- On plain HTTP a browser withholds what it keeps for secure pages: copying to the clipboard from a button, and notifications, may not work.
- At most 128 connections are served at once; one past that is closed when it arrives. A pairing request must send its body within 10 seconds, or it is refused and its connection let go.
