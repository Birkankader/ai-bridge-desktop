# Security policy

## Supported versions

Security fixes go into the next release only. The app checks for updates by itself (Settings → Updates & about),
so keeping it current is enough.

## Reporting a vulnerability

Please report a vulnerability privately, not in a public issue: open the repository's **Security** tab and choose
**Report a vulnerability** (GitHub's private vulnerability reporting). Include:

- the AI Bridge version and your operating system,
- what an attacker can do, and what they need first (a malicious repository, web page, MCP server or model reply,
  access to the machine, …),
- the steps or a proof of concept.

The maintainer aims to answer within a week and to agree on a date for publishing the issue once a fix is released.

## Scope

In scope: the desktop app and its helper program (`ai-bridge-agent-tools`), the built-in agent's tools, approvals
and sandboxing, the handling of keys and tokens, the update feed and its signature checks, the installer, and the
office server (`ai-bridge-office-server`).

Out of scope: vulnerabilities in the external agents AI Bridge can drive (Claude Code, OpenCode, DeepSeek, Codex), in model
gateways, or in Jira and Bitbucket themselves. Report those to their vendors.
