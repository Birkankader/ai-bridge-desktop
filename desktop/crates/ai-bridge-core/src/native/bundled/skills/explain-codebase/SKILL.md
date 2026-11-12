---
name: explain-codebase
description: Use when the user asks how a project, a feature or a piece of code works, where something happens, or wants to get oriented in an unfamiliar repository. Reads the real code paths and explains them with file and line references. Changes nothing.
argument-hint: "[question, feature or path]"
---

# Explain a codebase

Answer from the code, not from what such projects usually do. Every statement about this project points at the place that shows it.

## 1. Fix the question

Decide which kind of answer is wanted: a map of the whole project, how one feature works end to end, where one thing happens, or why something is built the way it is. Answer that one. If the question could mean two different things, ask.

## 2. Read from the outside in

- **Whole project.** The README and docs, the build and package files (what it is, its language, its dependencies, its commands), the top-level folders, then the entry points: `main`, the server start, the route table, the command list, the UI root.
- **One feature.** Find where it starts (a route, a command, a button, a message, a scheduled job) and follow one real request through every layer to where it ends: storage, a response, a side effect. Read each function on the path; do not guess from its name.
- **Where is X.** Search for the user-facing text, the error message, the endpoint, the setting key or the type name. Follow the definition and its references rather than text matches alone.
- **Why.** Read the comments, the tests, the docs and `git log` or `git blame` for the lines in question. If the reason is recorded nowhere, say that it is your inference.

Search several places at once, and read whole functions rather than a few lines. Stop when you can state the path without gaps.

## 3. Explain

- Start with the answer in two or three sentences.
- Then the path, in the order things happen, each step with `path:line` and the name of the function or type. Say what data moves between the steps.
- Name the few files someone must know to work on this, and what each is for.
- Point out what is surprising: indirection, generated code, a second implementation, a setting that changes the path, a known trap.
- Use a small diagram or a numbered sequence when more than three parts interact.

Match the depth to the question. Leave out a tour of every folder nobody asked about.

## 4. Be exact about certainty

Separate what you read in the code, what you ran, and what you inferred. If part of the path is in code you could not read (a binary, a service, a closed dependency), say where your knowledge stops. Do not change any file.
