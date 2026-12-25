# Cheaper summaries, a per-chat cache key and a side model

## Summaries read the provider's cache

When a chat is summarized, the request now repeats the chat's own request up to the point the summary covers: the same system prompt, the same project rules and environment, the same tools and the same history, byte for byte, with one instruction at the end. On a provider that caches by prefix almost all of that request comes from its cache, at the cached price.

The instruction says that everything above it is a record to summarize, not instructions to obey, and that the tools cannot be called. The tools are in the request only because they are part of the cached prefix. A reply that calls one runs nothing: the request counts as failed.

The older form stays as the fallback, with the conversation as serialized data and no tools. It answers when:

- the gateway refuses the request, or the model answers it with a tool call;
- the reply is not a summary: with the whole history in front of it a model may just go on with the work, so a reply under none of the summary's headings is not committed;
- the request is too big for the window.

After a refusal, a tool call or a reply that is not a summary, that gateway and model get the serialized form directly until the app restarts, so the same failure is not paid for at every summary. An outage is not a reason to change form: the request is waited out as usual.

## A shorter system prompt

The default system prompt is about half its old size, because what each tool does is already in that tool's description. Every safety rule stays. Text you wrote in **System prompt** is untouched.

## Per-chat cache key

Each request of a chat carries one stable key, as `prompt_cache_key` in the body and as the `x-session-affinity` and `x-session-id` headers, so a gateway that keeps caches by key or routes by session keeps the chat where its cache is. The key is a hash: the chat's own ID does not leave the app.

A gateway that answers such a request with HTTP 400 or 422 gets the same request once without the key, and if that works it gets no key until the app restarts. **Per-chat cache key** in Settings › Agents & models › Advanced turns it off. A value you set yourself in **Extra request body** or **Request headers** stays. The Messages API has no such field, so it is not sent there.

## Cache markers on the OpenAI protocol

Requests carry `cache_control` markers on the last tool, the first and last message of the prompt, and the end of the conversation, for a gateway that reads them; GLM and OpenAI cache by themselves and ignore them. This was the **Cache markers** switch, off by default, until [New defaults](../127-new_defaults/en.md) made it always on. A gateway that answers HTTP 400 or 422 to them gets the same request without them, and that endpoint gets none until the app restarts.

## Side model

**Side model** in the **Helper models** box (Settings › Agents & models) is an optional cheaper model on the same gateway, typed or picked from the gateway's list. When set it writes chat titles and commit messages. Empty means the profile's own model does, as before. A new profile starts with `GLM-5.3-Flash-Low`, the cheaper model of the gateway this app is set up for.

If a commit message fails on the side model, the profile's own model is asked once. A title that fails stays the title made from the first message.

**Summaries use the side model** sends summaries there too. It is off by default, because the chat's own model reads most of a summary from its cache and a side model reads none of it; it gets the serialized form. If it fails, the chat's own model writes the summary.
