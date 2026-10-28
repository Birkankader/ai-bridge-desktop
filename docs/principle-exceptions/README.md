# Record of principle exceptions

> Last updated: 2026-10-27
> Do not record the revision history by editing this file; check it with `git log`.

The **★ Core Principles** in `CLAUDE.md` are principles. They are different from laws that must be obeyed without exception, but they are a baseline to follow as far as possible, and the default is always "keep them".

However, in special cases only, a principle may be violated. Such violations **must not fade from memory**, so they are recorded in this folder.

## When an exception is possible

One of the following must apply.

- It is unavoidable because there is no other alternative
- The exception's approach has an overwhelmingly greater benefit than the approach that keeps the principle (a human makes that judgment)
- The exception's approach is the most fundamentally correct way to implement the feature, compared with the approach that keeps the principle

All three are **judged by a human.** Agents and contributors do not sidestep a principle by concluding on their own that "the benefit is large" or "this way is more correct". An agent's job ends at assembling the grounds for the judgment and bringing them to a human.

## Procedure to follow when violating a principle

1. **Always obtain the user's direct judgment.** Agents and contributors do not violate a principle on their own judgment.
2. **Document in this folder why that judgment was made.** The document is committed, and its file name **must include the issue or PR number**. At the top of the document, include the last updated date and time, and a note that the revision history is to be checked with git.
3. **Link the document as a bullet point directly below the relevant principle in `CLAUDE.md`.** This is so that people reading the principle see that the exception exists in the same place.

## File name rule

```
NNN-short-topic.md      NNN = issue or PR number
```

## Recorded exceptions

- [363-mcp-status-control-request.md](./363-mcp-status-control-request.md) —
  Use the undocumented `control_request{subtype:"mcp_status"}` as the first choice for listing MCP servers
- [356-rewind-and-fork-hidden-cli-flags.md](./356-rewind-and-fork-hidden-cli-flags.md) —
  Implement rewind and fork with CLI flags not shown in `--help` (`--rewind-files`, `--resume-session-at`)
- [25-initialize-control-request.md](./25-initialize-control-request.md) —
  Read the model and command lists from the undocumented `control_request{subtype:"initialize"}`
- [270-reload-plugins-side-question-control-requests.md](./270-reload-plugins-side-question-control-requests.md) —
  Run `/reload-plugins` and `/btw` through the undocumented `reload_plugins` and `side_question` control requests
