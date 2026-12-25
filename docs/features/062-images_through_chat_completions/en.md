# Images reach models whose gateway reads them only on Chat Completions

> Related: **Claude Code models that can't see images** (`textOnlyModels`, AI Bridge 0.6); `Ai-Bridge-UI-Refactor` branch

## What's new

Some company gateways put an OpenAI-compatible model behind both APIs: the
Anthropic-style `/v1/messages` that Claude Code speaks, and the OpenAI-style
`/v1/chat/completions` that most chat screens use. On some of them text works
on both, but a message with an image fails on `/v1/messages` (an
`Internal server error`, or a stream that ends without a word), while the same
image sent to `/v1/chat/completions` gets a proper answer.

For such a model you can now send images anyway. List it in
**Settings → Agents & models → Claude Code → Advanced → Claude Code images through /v1/chat/completions**,
by its id, and a message with a picture gets an answer about the picture
instead of silence. The list starts with the models the build names
(`AI_BRIDGE_ORG_CHAT_COMPLETIONS_IMAGE_MODELS`), else empty; empty it to turn the feature off.

## How to tell whether you need it

Your gateway is set in `ANTHROPIC_BASE_URL`, text chats work, and a message
with an image never gets an answer, in AI Bridge and in the terminal alike.
If the same model answers about the image in another chat screen on the same
gateway, this setting is for you.

If the model cannot see images at all, use **Claude Code models that can't see
images**, the setting above it, instead: that one sends a text description (OCR
text, layout, colors) in place of the image.

## How it works

- The entry is a model id, without regard to case; `*` matches anything
  (`my-*`, or `*` for every model). The setting can be global or per project.
- With a model listed (the default list counts) and a gateway in
  `ANTHROPIC_BASE_URL`, AI Bridge starts a
  small local server on `127.0.0.1` and points the Claude CLI at it. Every
  request goes on to your gateway unchanged, except one: a `/v1/messages`
  request for a listed model that carries an image, including screenshots a
  tool returned. That request goes to the gateway's `/v1/chat/completions`
  instead, and the answer is turned back into what `/v1/messages` would have
  sent, streamed as it arrives.
- Text, images, tools and tool results, the system prompt, the token limit,
  temperature and stop sequences all carry over. The model's thinking is not
  shown for these requests, and the thinking budget is left to the gateway's
  default.
- Your credentials and any custom headers go to the gateway as the CLI sent
  them; the local server adds nothing and is reachable only from this
  computer. With an HTTP proxy set (`HTTPS_PROXY`), `127.0.0.1` is added to
  `NO_PROXY` for the CLI.
- Nothing changes in the saved conversation: the CLI writes the same
  transcript either way.
- It applies to chats run by the Claude Code CLI. ACP harnesses such as
  OpenCode use their own connection, and Bedrock, Vertex and Foundry are left
  alone.

Changing the list restarts the chat's CLI process with your next message.
