---
name: refactor
description: Use when the user asks to restructure, clean up, simplify, rename, split or deduplicate code without changing what it does. Works in small steps that each keep the tests green, and proves that behaviour stayed the same.
argument-hint: "[file, function or area]"
---

# Refactor

A refactoring changes how the code is built and nothing about what it does. If behaviour has to change too, do that as a separate change, before or after, and say which.

## 1. Agree on the target

- State what is wrong with the structure now and what it should look like after: one sentence each. If the user gave no goal, propose one and wait for a yes on anything larger than one file.
- Find everything that uses the code you will touch: callers, subclasses, tests, configuration, reflection, generated code, documentation, other languages across an interface. Search by name and by string.
- Anything public (an exported name, a wire or file format, a command-line flag, a database column) stays as it is unless the user asks otherwise.

## 2. Make sure you would notice a break

- Run the tests that cover this code before you touch it and note the result. Failures that exist already are not yours to fix here; name them.
- If nothing covers the behaviour you are about to move, write tests that pin it first, as it is today, quirks included.

## 3. Go in small steps

One kind of change at a time, each leaving the code working:

- rename; extract a function, a type or a module; inline one; move one; replace a conditional or a duplicated block with one shared piece; change a signature and all its callers together.

After each step, build and run the tests. If a step breaks something, undo that step and take a smaller one instead of fixing forward. Keep moves and edits apart: move a block unchanged first, then edit it, so the diff shows what really changed.

## 4. Do not change behaviour by accident

Watch for the quiet ones: the order of side effects, which errors are raised and when, default values, evaluation that used to be lazy, a comparison that was by identity, logging and metrics other things read, timing and locking. Do not fix a bug you find on the way inside the same change: report it.

Stop before the code is "perfect". Leave out reformatting, renames that were not asked for, and new abstractions with a single user.

## Report

Say what the structure was and is now, the steps you took, the test command and its result before and after, anything public that changed, and any defect you found and left alone.
