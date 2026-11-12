---
name: security-audit
description: Use when the user asks whether code is safe, or for a security review of a change, an endpoint or a project. Traces untrusted input to where it can do harm and reports each weakness with file, line, how it is exploited and the fix.
argument-hint: "[branch, commit range or path]"
---

# Security review

Report only weaknesses an attacker can use. A finding needs three things: where untrusted data comes in, the path it takes, and the place it does harm. Without all three it is a question, not a finding.

## 1. Draw the boundary

- List where data from outside enters: HTTP parameters, headers and bodies, files the user uploads or opens, command-line arguments, environment variables, messages from other services, the database when other users can write to it, and the text of web pages or model output.
- List what must be protected: other users' data, credentials and tokens, the file system, the shell, the database, internal network addresses.
- With a diff, start from the changed lines and follow each one out to both lists. With a whole project, start from the entry points.

## 2. Follow the data

For each entry, follow the value to every place it is used and check:

1. **Injection.** A shell command built from a string, SQL built by concatenation, a template or HTML written without escaping, a regular expression, an LDAP or XPath query, `eval`, a deserializer that can build arbitrary types.
2. **Paths.** A file name or archive entry joined to a folder without rejecting `..`, absolute paths, drive letters and links. A check done on one path and the open done on another.
3. **Access control.** An action or an object id with no check that this user may reach it. A check in the page but not in the handler. An id that can be guessed and is not tied to the session.
4. **Authentication and sessions.** Passwords stored or compared badly, tokens that do not expire, a session not renewed at login, secrets compared with a non-constant-time compare.
5. **Requests made for the user.** A URL from input fetched by the server (internal addresses, redirects, other schemes). A state-changing request with no origin or token check.
6. **Secrets.** Keys, tokens or passwords in code, in defaults, in logs, in error messages, in URLs, or in files the repository tracks.
7. **Cryptography.** Home-made schemes, a fixed IV or nonce, a weak hash for passwords, random numbers from a non-secure generator where a secret is made, certificate checks turned off.
8. **Limits.** Input with no size bound that is parsed, stored or looped over; a regular expression that backtracks; an archive that expands without a limit.
9. **Dependencies and configuration.** A dependency with a known flaw on a path this code uses, a debug mode left on, permissive CORS, a default admin account, a listener on every interface.

## 3. Confirm

Read the path again and look for the check you may have missed: a validator, a framework default, a type that cannot hold the bad value. If you can run the code, try the input. State what you confirmed by running and what you only read.

## 4. Report

For each weakness: `path:line` of the entry and of the harm, the severity (critical, high, medium, low) with the reason, the exact request or input that exploits it, and the fix in code. Prefer the fix that removes the class of flaw (a parameterized query, an allow-list, a safe API) over a filter for one input.

Then say what you reviewed and found sound, and what was out of reach. Never put a real secret you found into the report: name the file and line only. Change nothing unless the user asks.
