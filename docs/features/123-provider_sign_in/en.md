# Signing in to a provider

A provider profile can sign in instead of holding an API key. Settings › Agents & models › Sign-in takes the details of your own OAuth client: authorization URL, token URL, client ID, scopes and, where the server offers it, a device authorization URL. The API key stays the default and does not change.

This is for an issuer you are entitled to use. AI Bridge ships no vendor's client ID and does not present itself as another product's client: that would put your account at risk. There is no field for a client secret, and a profile refuses one.

- **Sign in with the browser** uses the authorization code flow with PKCE and a loopback redirect.
- **Sign in with a code** uses the device flow: type the code on any device.

## Tokens

Tokens are kept as native MCP sign-ins are: on Windows in Credential Manager under `ai-bridge/native-provider-oauth/<profile>/<generation>/<part>`, elsewhere in `~/.ai-bridge/native-provider-oauth.json` (mode 0600 on Unix). They are never shown, logged or written to a chat. A login is bound to the profile's endpoint, protocol and issuer details, so changing any of them means signing in again and a new endpoint never receives the old token.

## A chat outlives its tokens

A token close to its expiry is renewed before the request, and requests that need it at the same moment share one renewal, so an issuer that rotates refresh tokens is not hit with a used one.

- **The issuer cannot be reached.** That is an outage, and the chat waits it out as it does for a provider. The login stays.
- **The provider refuses a token.** It is renewed once and the request goes out again.
- **Only you can help** (the refresh token was refused, or the renewed token was too). The chat says so and the same turn waits. After you sign in it goes on from where it was; nothing is lost and no turn fails. Stop ends the wait.
