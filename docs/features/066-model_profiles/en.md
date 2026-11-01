# Two providers, several connections, and a model per chat

The built-in AI Bridge agent used to have one connection and one model, chosen globally. You can now
keep several named connections, pick a protocol per connection, and give each chat its own model —
including a chat that talks to a different company from the one next to it.

## Named profiles

Settings › Agents & models starts with the list of your provider profiles. Each one has its own
name, protocol, endpoint, model, request budget, optional context window, image capability, command
environment names and credential.

- **Add profile** creates an empty one. **Duplicate** copies a profile's non-secret settings — the
  copy deliberately starts without the stored key, so you enter the credential again before using it.
- **Rename** happens in the row itself; **Delete** asks once, and the last remaining profile cannot be
  deleted, because a chat always needs a destination.
- **Use for new chats** chooses the active profile: the one a new chat starts from. The fields below
  the list edit whichever profile is active, and that section's heading names it, so it is always
  clear which connection is being changed.
- **Test connection** tests exactly one profile and reports what it answered.

A credential is write-only, exactly as before: it is never shown, never exported, never journaled and
never copied into a project. A profile you do not use keeps its own configuration untouched.

If you already had a connection from an earlier release, nothing changes on its own: it appears as a
single profile named after its endpoint's host, keeps working, and is only rewritten the next time you
save something in these settings.

## A model per chat

The model chip in the composer is now a real picker for the built-in agent:

- the chat's current connection and model,
- every other profile you have,
- the models your provider itself lists, and
- a field for the exact model ID, for providers that do not publish a list.

Choosing one applies from the **next** message — never in the middle of a running turn — and the
transcript records it as one quiet line, `Switched to …`. A new chat starts from the active profile,
and a model you pick before its first message travels with that first send; once the send is admitted
the chip shows the choice the chat stored, and reopening the chat shows the same one.

Switching the connection mid-chat sends the rest of the conversation to another provider. The picker
says so in one line before you do it. The context window, the image capability, the request budget
and the command environment all follow the connection the chat uses, and delegated tasks and
compaction use the chat's current model.

**Refresh** on the model row asks the provider's documented model-list endpoint and shows what it
offers. The request carries your credential only to that exact endpoint, is bounded in time and size,
and the answer is cached in memory for that profile — never in a project. A provider whose endpoint
does not expose such a list simply keeps the typed field.

## A second protocol: Anthropic Messages

A profile can now speak either **OpenAI Chat Completions** or **Anthropic Messages**. The second is
the documented HTTP API, implemented directly in the app (no SDK): streaming, tool calls, usage and
images. The endpoint must be the Messages API URL ending in `/messages`, and the key is sent as
`x-api-key` with the `anthropic-version` header.

**This protocol has not been run against the real Anthropic service yet.** It is verified only against
scripted local streaming responses. Treat a Messages profile as new until you have tested it with
your own gateway.

## What is deliberately not built

**Automatic provider fallback is not built.** It would silently send a conversation to another
company. When a provider keeps failing, the error row offers **Switch model…**, which opens the picker
so the choice stays yours.

If a chat's saved profile is deleted, the chat refuses to send and the picker says its choice is gone;
it never quietly continues on another provider. Deleting a profile is therefore a deliberate act, and
chats that used it must be pointed at a model again.
