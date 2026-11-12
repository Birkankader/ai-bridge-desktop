---
name: write-docs
description: Use when the user asks for documentation, such as a README, a guide, API reference, code comments or a change to existing docs. Writes from what the code really does, for a named reader, and checks every command and example by running it.
argument-hint: "[what to document]"
---

# Write documentation

Documentation is correct when a reader who follows it gets what it promises. Write only what you have read in the code or seen happen.

## 1. Reader and purpose

Decide who reads this and what they want to do afterwards: install and run the project, call an API, change the code, operate it. One document serves one of these. Write that down in one sentence and leave out what does not serve it.

Look at the documentation the project already has. Follow its place, format, tone, language and heading style. Extend an existing page rather than adding a second one that will drift apart from it.

## 2. Gather the facts

- Read the code, the configuration, the build files and the tests. The tests show how the code is meant to be used.
- For every command, option, default, environment variable, path and version you will mention, find where it is defined.
- Run the steps yourself where you can: install, build, start, the examples. What you could not run, mark as not verified in your report, never in the text as fact.

## 3. Write

- Start with what the thing is and what it is for, in two or three sentences. Then the shortest path to a working result.
- Order by what the reader does, step by step, each step with its exact command and what they should then see.
- Give one complete example that works when copied, before any list of options.
- Say the limits and the common failure with its fix. Leave out history, apologies and marketing.
- Short sentences, the same word for the same thing every time, code and paths in code formatting, no step hidden in a paragraph.

For reference pages, document each item the same way: what it does, parameters with type and default, what it returns, errors, a short example. For comments in code, explain why and what must stay true, not what the next line does.

## 4. Check

- Run every command and example from the text, in a clean state if you can.
- Check every path, link and name against the repository.
- Read it once as the reader from step 1: is anything used before it is explained, is a step missing?

## Report

Say which files you wrote or changed, what you verified by running, and what is still unverified or was left out on purpose.
