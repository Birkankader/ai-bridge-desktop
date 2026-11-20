# Speak into the composer

The composer has a microphone again. Press it (or **Alt+D** while the box has the focus), say what you want and stop
talking (or press it again), and the words appear in the box where the caret was. Nothing is sent to the agent: you read the text, change
it if needed, and send it as you would a typed message.

Plugin-era releases had dictation through a private Claude endpoint and a separate kit; that went with the move to
the desktop app. This one uses a speech-to-text model on your own provider, so it works with the built-in agent's
gateway and needs no Claude login.

## Turning it on

Settings › Agents & models › AI Bridge › **Speech-to-text model**. Type the model's exact ID or pick it from the
provider's list with Refresh, for example `whisper-large-v3`. Like the embedding model, the field belongs to the
provider profile: the request goes to the same server as the chat's own requests (`…/v1/audio/transcriptions` beside
`…/v1/chat/completions`, the model named in the form and again as `?model=` in the address, which
some gateways need to route the request), with the same key and the same custom headers, and to nothing else.

An empty field takes the microphone away again. The microphone shows only while some profile names a model.

**Spoken language** under the field tells the model which language to listen for. **Detect** (the default) lets the
model hear it; Whisper does that well for a sentence or more, but a few words of Turkish can come back as another
language, and naming the language fixes that.

## What happens

- **Which profile.** The chat's own profile when it names a speech-to-text model, else the active profile, else the
  first profile that names one. So one profile with Whisper is enough, whatever model the chat runs on.
- **Recording.** A press starts it. It ends by itself when you have been quiet for 1.8 seconds after speaking,
  or at the next press; quiet before you start speaking never ends it. While it runs the button turns red and three bars rise with
  your voice: a muted microphone or the wrong input device shows at once, not when no text arrives. A recording
  stops by itself after five minutes.
- **The request.** The recording is turned into 16 kHz mono WAV in the window (one minute is under 2 MB) and sent once
  as the documented OpenAI form (`file`, `model`, `response_format=json`, and `language` when one is set). A gateway
  that wants the audio file alone as the body (`Content-Type: audio/wav`, the language as `&language=`) answers the
  form with an error; when that error is one the shape could explain (400, 415, 422, 500, 502), the same recording goes
  once more that way, and the shape that worked is used first for that address and model until the app quits. WAV,
  because it is the one format every Whisper server reads; WebM, which the web view records, is refused by some
  self-hosted ones. While the words are on their way the button shows a spinner.
- **The words.** They go in at the caret, with a space where they would otherwise run into a word; nothing typed is
  replaced. If you clicked elsewhere while speaking, they go where the caret was when you started.
- **Nothing is kept.** The recording lives in memory for the one request; it is not written to disk, journaled or
  logged. `desktop.log` notes only the model, the size and how long the request took.
- **A failure** is a line under the box with the provider's own words (`HTTP 404 … model not found`), and the draft
  is left as it was.

## The microphone permission

The app's own page gets the microphone without WebView2's "wants to use your microphone" prompt: that prompt is a
browser asking about a web site, and here the page is the app. Only the microphone is answered this way and only for
the app's own page; the browser preview, which has a web view of its own, keeps WebView2's prompt. Windows' own
switch still decides: if microphone access is off for desktop apps in Settings › Privacy & security › Microphone, the
line under the box says so.

A paired device can use the microphone only where its browser allows recording, which on plain HTTP it does not; the
button is not shown there.

## Not covered

- Live text while you speak: the words come once, after you stop. A Whisper endpoint answers a whole file.
- Hold-to-talk: a press toggles. Alt+D is not yet a key you can rebind.
