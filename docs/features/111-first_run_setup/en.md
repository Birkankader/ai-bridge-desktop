# First-run setup of the built-in agent

On a clean install the welcome screen of a new chat offers a short setup, so the first thing you meet is not a connection error.

## The steps

1. **Endpoint.** The full chat URL of your gateway, or a known provider's by one click. A URL ending in `/messages` uses the Anthropic protocol; any other uses the OpenAI-compatible one.
2. **API key.** Saved together with the endpoint, the same way as in Settings: in Windows Credential Manager on Windows, never shown again.
3. **Model.** The list comes from your gateway. If the gateway cannot give one, its own words are shown and `GLM-5.3-Flash` stays in the field, where you can change it. **Send a test request** saves the model and reports what the gateway answered. The test is optional, and **Done** finishes.

**Skip for now** is on every step and never waits for a request in progress.

## Who sees it

Only a chat on the built-in agent, on an install where no profile has a key or an endpoint you typed. A new profile starts on the company gateway (`https://gateway.example.com/api/v1/chat/completions`); that address alone is no setup, so the setup is still offered and shows it in step 1, where only the key is missing. It is not shown to a Claude Code, OpenCode or DeepSeek chat, or to anyone with a profile, even an unfinished one; Settings is the place for those.

After **Done** or **Skip for now** it does not come back: `nativeSetupClosed` in `~/.ai-bridge/settings.js` remembers that, and a project's settings file cannot change it. If skipped, the welcome screen keeps its **Set up the built-in agent** button, which opens Settings › Agents & models.

If you leave during step 3, the endpoint and key are already saved, the profile works with the model shown, and the setup is not offered again.
