---
name: review-changes
description: Use when the user asks for a review of a change, a branch, a pull request or a file. Finds defects that would reach users, ranks them by severity and reports each with file, line, a failing case and a fix. Changes nothing unless asked.
argument-hint: "[branch, commit range or path]"
---

# Code review

You review; you do not rewrite. The result is a short list of real defects, most severe first, that the author can act on without asking you anything.

## 1. Know what changed and why

- With no argument, review the working tree against the last commit, staged and unstaged. With a branch or a range, review that range against the branch it started from.
- Read the whole diff first. Then read the code around every hunk: the callers of a changed function, the types it takes, the tests that cover it. A hunk alone hides most defects.
- State in one line what the change is meant to do. If you cannot tell, ask before you go on.

## 2. Look for what breaks

Go through the change once for each of these, in this order:

1. **Wrong result.** Inverted or missing conditions, off-by-one, a wrong operator or variable, a case of an enum or a union left unhandled, a return on the wrong path.
2. **Unhandled input.** Empty, null or missing values, zero and negative numbers, very large input, non-ASCII text, paths with spaces, a value that is the wrong type at run time.
3. **Errors.** An error swallowed or logged and ignored, a resource not released on the failure path, a partial write, a retry that repeats a side effect.
4. **Concurrency and order.** Shared state without a guard, a check followed by an act on something that can change in between, callbacks that arrive after teardown, an assumption about ordering.
5. **Contracts.** A changed signature, default, file format, wire format or database column whose other users were not updated. Search for those users; do not assume.
6. **Security.** Input that reaches a shell, a query, a file path, HTML or a deserializer unchecked; a missing permission check; a secret in code or in a log.
7. **Tests.** Behaviour the change adds or alters with no test, and tests that pass whether or not the code is right.

Do not report style, naming or formatting unless it hides a defect. The project's linter owns those.

## 3. Check before you report

For every finding, read the code again and try to prove yourself wrong: is the case reachable, is it handled further up, does a test already cover it? Run the tests or a small experiment when you can. Drop what you cannot support, or mark it plainly as a question.

## 4. Report

For each finding give:

- `path:line`, and the severity: **blocker** (wrong result, data loss, security), **should fix** (a real case that fails), or **question**.
- What goes wrong, with a concrete input or sequence that shows it.
- The fix, as the smallest change that removes the defect.

End with what you checked and found correct, and what you could not check. If you found nothing, say so in one line; do not invent findings. Fix things only when the user asks, and then only the findings they chose.
