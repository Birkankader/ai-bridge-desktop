# Your model key in Windows Credential Manager

The built-in agent's provider key is no longer described as "stored privately" when it was only a
file. On Windows it now goes into **Windows Credential Manager**, and Settings says exactly where it
is. Nothing is migrated behind your back.

## What changed

- **Where the key is.** On Windows, a new key is written to Windows Credential Manager under
  `ai-bridge/native-provider/<profile id>` — one entry per provider profile. On Linux and macOS
  there is no store the app can reach without bundling another library, so the key stays in
  `~/.ai-bridge/native-provider.json`, which is mode **0600**: only your account can read it.
- **The UI tells the truth.** Settings › Agents & models names the place:
  **Stored in Windows Credential Manager**, **Stored in a file only you can read** (0600),
  **Stored in a file in your profile** (the key an older release left in the file), or
  **From environment: NAME** when the key comes from an environment variable.
- **A failed save is a failure.** If Windows Credential Manager refuses the key, the save fails with
  that reason. The key is not quietly written to the file instead.

## Moving a key you already have

A key that is already in `native-provider.json` **keeps working**; nothing is moved automatically and
nothing is deleted without your click. When the profile's key is still in the file and the app can
reach Windows Credential Manager, the API key row offers one action: **Move key to Windows Credential
Manager**.

It writes the key, reads it back, compares it, and only then rewrites the file without the field. On
any failure the file is exactly as it was, and the message says what failed. If you would rather keep
the key in the file, do nothing: it stays there and the app keeps reading it.

Clearing a key (**Clear key**) deletes it from the credential store as well as from the file.

## What this does not promise

- It is not a hardware token or a second factor: it is the Windows store the operating system
  protects for your user account, which is stronger than a file setting.
- A key stored by Windows Credential Manager can be seen by programs running as you, like any
  credential store. It is not encrypted against the same user.
- Linux and macOS keep the file with mode 0600; the app says so instead of claiming a store.
- A credential is never shown again after saving: it never appears in the settings screen, a
  transcript, a log or a chat journal.
