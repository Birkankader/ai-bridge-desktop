# Use the undocumented `control_request{subtype:"mcp_status"}` to list MCP servers

> Last updated: 2026-09-02
> Do not record the revision history by editing this file; check it with `git log -- docs/principle-exceptions/363-mcp-status-control-request.md`.

- Related issue: [#363](https://github.com/Swttch/swttch/issues/363)
- Related PR: [#388](https://github.com/Swttch/swttch/pull/388)

## Which principle does this violate

Two of the **★ Core Principles** in `CLAUDE.md`.

**No. 2, "Independence from official support"** — "Do not depend on undocumented internal protocols".

**No. 3, "Imitate only the UX of reference products"** — this item, of all things, **names this very case as a forbidden
example**: "Even if Cursor uses the undocumented internal protocol `control_request{subtype:"mcp_status"}`
to query MCP status, we implement that screen with the official `claude mcp list` command."

We do what that sentence says not to do. The principle text was left unchanged, and this is recorded here as an exception.

## Under which criterion is this an exception

Of the three criteria in the [README](./README.md), it meets **the second and the third**. **It does not meet the first (unavoidable
because there is no other alternative).**

Let us make this clear first. The official command path (`claude mcp list` + `claude mcp get`) **still
works today**, and the container leak that path creates was already covered by a reclaim mechanism in the same PR. This is not
a case of "the feature cannot work with the official path alone".

What applies are the two below.

### Criterion 3 — it is the most fundamentally correct way

This is the core ground for this exception.

The question the MCP panel must answer is "**which servers can my chat actually use right now?**" The party that
holds the information to answer that question is **the very process that chat is attached to**.

The official path does not ask that process. Instead it shows **the result of launching a separate, new CLI and probing the
servers from scratch**. The two values can diverge. If a server dies after the session starts, the session can no longer use
that server while the panel says `Connected`; and if a server the session is holding onto fails in a fresh probe, only the panel
says `Failed`.

In other words, the official path **is answering a different question.** No matter how well that answer is polished, it does not
become the answer to the original question. It is the kind of problem neither a reclaim mechanism nor better parsing can resolve.

`mcp_status` asks that process itself. Divergence structurally does not exist.

### Criterion 2 — the difference in benefit is overwhelming

Correctness alone is enough of a ground, but the remaining differences point the same way.

**A machine was parsing output made for humans to read.** The output of `claude mcp list`/`mcp get` is
not a contract. Status detection once broke merely because the Windows console replaced `✔` with `√`
([#319](https://github.com/Swttch/swttch/issues/319)). `stripStatusIcon()` in `mcp-parser.ts`
is a product of that incident. On top of that, `mcp-manager.ts` itself describes `claude mcp get` as
"brittle", throws away the config it received, and re-reads it from the settings files to overwrite it. **We
already did not trust that output.**

**Three mechanisms shrink to one.**

| What we get | Mechanism used on the official path |
|---|---|
| Name, status | Parsing `claude mcp list` text |
| scope | Parsing `claude mcp get` text |
| config | Reading the settings files directly (because the two above can't be trusted) |
| tools | Connecting directly to the server with our MCP SDK |

A single `mcp_status` response contains all of this, and even brings `serverInfo`, which we could not get at all.

Whether it is "overwhelming" is for a human to judge, and as noted under "User judgment" below, the developer adopted it after comparing
the two paths.

### What does not count as a ground: the container leak

The trigger for `#363` was 2 containers per refresh, and `mcp_status` brings that to 0. However, **if this were
the only benefit, the reclaim mechanism would have been enough, so on its own it cannot ground an exception.** It counts only as a benefit
added on top of the two criteria above.

## How was the scope of the violation narrowed

What principle No. 2 really aims to prevent is **dependence**: ending up in a state where "it works in the CLI but only the GUI is blocked".
So three things were enforced to make sure dependence cannot arise.

- **The official command path is alive in the code.** It is not an alternative on paper but code that runs today
  (`listServersViaCli()` in `mcp-manager.ts`).
- **If the undocumented path fails, it automatically falls back to the official path.** If there is no response, an error,
  or no CLI to ask (before the first chat message), it falls back silently. The user does not need to know
  what failed.
- **Even if the undocumented path disappears forever, the feature keeps working.** It only gets slower and the correctness/robustness
  problems described above come back; it does not disappear.

The fallback path actually runs every day. If you open the panel before starting a chat, that path answers, so it is not the kind of fallback
that becomes dead code and quietly rots.

## Conditions under which this exception is no longer justified

If any one of the following holds, this exception is withdrawn and we return to the official path.

- The fallback path no longer runs. The moment the fallback becomes dead code, this is no longer
  an auxiliary optimization but a dependence.
- The feature **disappears** when `mcp_status` goes away. Getting slower is allowed; disappearing is not.
- The official command improves in a way that resolves criteria 2 and 3. For example, if a machine-readable contract like
  `claude mcp list --json` appears and it reports **the state of the running session itself**, the ground for criterion 3
  disappears entirely.

## User judgment

In a conversation on 2026-09-01, the developer (@yhk1038) compared the two paths and directly instructed that `mcp_status` be made
the first choice.

On 2026-09-02, they instructed that this document be written, making clear that this adoption is **an exception, not a revision of the principle**,
and on the same day added "the benefit is overwhelmingly greater" and "it is the most
fundamentally correct way to implement the feature" to the exception criteria. This case stands on those two criteria.
