# One rate limit for every request to a gateway

When your model gateway answers **HTTP 429** ("too many requests"), the built-in agent now waits for it as one app instead of as many separate requests.

## What changed

A chat on the built-in agent can have several requests going to the same gateway at once: the chat itself, the subagents it delegated work to (up to **Subagents at once**, three by default), a summary, a title. Until now each of them backed off on its own after a 429. The others kept asking while one waited, and when their waits ended they all came back at the same moment, which is how a rate limit gets hit again.

Now a 429 to any of them holds all of them:

- **Nobody asks while the gateway said to wait.** The wait is the one the gateway asked for (its `Retry-After` header, or a "retry after N seconds" in its answer), at most a minute. When it did not say, the wait is 1, 2, 4 … seconds, growing with each 429 that comes after the app already knew of the last one. A burst of 429s to requests that were all sent together counts once.
- **Then one at a time.** When the wait is over the requests go out a second apart, not all together, until the gateway answers one of them.
- **The first answer opens the way.** As soon as the gateway answers a request normally, the next ones go at once.

The gate is kept for each gateway address and provider profile, so a second profile with its own key at the same address has its own. It lives only while the app runs and is forgotten after two minutes without use.

## What you see

While a request waits for another request's 429, the chat's wait notice says so, for example:

> Provider 429 to another request · this one waits 3 s before it goes.

Waits shorter than a second (the spacing between requests after a 429) are not shown. In **Look at a turn step by step** (the chat's ⋮ menu) the wait is listed with the request's retries as *HTTP 429 to another request, waited 3 s*.

Nothing else changes: a request still tries up to four times, a longer outage is still waited out by the turn's own recovery, a long `Retry-After` is still honoured, and an MCP sampling approval still sends exactly one request (it may wait at the gate before it goes).

## Where this lives

`desktop/crates/ai-bridge-core/src/native/rate_gate.rs`, used by every model request in `native/provider.rs`. See [the native runtime notes](../../desktop/NATIVE_RUNTIME.md).
