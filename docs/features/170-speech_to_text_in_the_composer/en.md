# Speak into the composer

The composer has a microphone again. Press it (or **Alt+D** while the box has the focus) and speak: it keeps
listening, and the words of each phrase appear in the box where the caret was as soon as you pause. Press it again to
stop. Nothing is sent to the agent: you read the text, change it if needed, and send it as you would a typed message.

The same works **anywhere on the computer**: **Ctrl+Alt+Space** opens a small listening window at the foot of the
screen, and your words are typed into whatever program you were writing in (see below).

Plugin-era releases had dictation through a private Claude endpoint and a separate kit; that went with the move to
the desktop app. This one uses a speech-to-text model on your own provider, so it works with the built-in agent's
gateway and needs no Claude login.

## Turning it on

Settings › Agents & models › AI Bridge › Helper models › **Speech-to-text model**. Type the model's exact ID or pick it from the
provider's list with Refresh, for example `whisper-large-v3`. Like the embedding model, the field belongs to the
provider profile: the request goes to the same server as the chat's own requests (`…/v1/audio/transcriptions` beside
`…/v1/chat/completions`, the model named in the form and again as `?model=` in the address, which
some gateways need to route the request), with the same key and the same custom headers, and to nothing else.

An empty field takes the microphone away again. The microphone shows only while some profile names a model. A new
provider profile starts with `Whisper-Large-v3` and Turkish (`tr`) as the spoken language; a profile you already had
keeps what it named.

**Language you speak when dictating** under the field tells the model which language to listen for. **Detect** (the default) lets the
model hear it; Whisper does that well for a sentence or more, but a few words of Turkish can come back as another
language, and naming the language fixes that.

## What happens

- **Which profile.** The chat's own profile when it names a speech-to-text model, else the active profile, else the
  first profile that names one. So one profile with Whisper is enough, whatever model the chat runs on.
- **Listening.** A press opens the microphone and it stays open until the next press. Each time you pause for 0.9
  seconds after speaking, what you said since the last pause (a phrase) goes to the model while listening goes on; a
  phrase is also cut at 25 seconds, since Whisper listens in 30-second windows. Quiet with no speech in it is never
  sent. While listening the button is red and three bars rise with your voice: a muted microphone or the wrong input
  device shows at once, not when no text arrives. The microphone closes by itself after 30 minutes.
- **The request.** Each phrase is taken from the audio graph as 16 kHz mono samples and written as WAV in the window
  (one minute is under 2 MB), and sent as the documented OpenAI form (`file`, `model`, `response_format=json`, and `language` when one is set). A gateway
  that wants the audio file alone as the body (`Content-Type: audio/wav`, the language as `&language=`) answers the
  form with an error; when that error is one the shape could explain (400, 415, 422, 500, 502), the same recording goes
  once more that way, and the shape that worked is used first for that address and model until the app quits. WAV,
  because it is the one format every Whisper server reads; WebM, which a web view's recorder makes, is refused by some
  self-hosted ones. The phrases go one after another, so their words arrive in the order they were spoken. After the
  last press the button shows a spinner until the last words are in.
- **The words.** They go in at the caret, with a space where they would otherwise run into a word; nothing typed is
  replaced. If you clicked elsewhere while speaking, they go where the caret was when you started, each phrase after the
  one before it.
- **Nothing is kept.** The recording lives in memory for the one request; it is not written to disk, journaled or
  logged. `desktop.log` notes only the model, the size and how long the request took.
- **A failure** is a line under the box with the provider's own words (`HTTP 404 … model not found`), the draft is
  left as it was, and listening stops, so one broken setting does not fail every phrase after it.

## Anywhere on the computer (Windows)

**Ctrl+Alt+Space** works while AI Bridge is running, in any program. A small window opens at the foot of the primary
screen and listens; it never takes the keyboard focus, so the program you were writing in keeps it. The words of each
phrase are typed there as you pause, as if you typed them (Unicode key presses), with a space between phrases. A line
break is typed as a space, because Enter would send a chat message or submit a form. Ctrl+Alt+Space again, or the X,
stops listening; the window closes once the last words are typed. It uses the active profile's speech-to-text model.

- If another program already holds Ctrl+Alt+Space, the shortcut does nothing and `desktop.log` says so.
- A program running as administrator does not take keys from AI Bridge (Windows' rule); the window then says the words
  could not be typed.
- A paired device cannot type on the computer: the request is refused from it.

## The microphone permission

The app's own page gets the microphone without WebView2's "wants to use your microphone" prompt: that prompt is a
browser asking about a web site, and here the page is the app. Only the microphone is answered this way and only for
the app's own page; the browser preview, which has a web view of its own, keeps WebView2's prompt. Windows' own
switch still decides: if microphone access is off for desktop apps in Settings › Privacy & security › Microphone, the
line under the box says so.

A paired device can use the microphone only where its browser allows recording, which on plain HTTP it does not; the
button is not shown there.

## Not covered

- Word-by-word text while you speak: the words of a phrase come when you pause. A Whisper endpoint answers a whole file.
- Hold-to-talk: a press toggles. Alt+D and Ctrl+Alt+Space are not yet keys you can rebind.
