---
name: write-tests
description: Use when the user asks for tests, for better coverage, or for a test of a bug or a new behaviour. Writes tests in the project's own framework and style that fail when the code is wrong, runs them and reports the result.
argument-hint: "[file, function or behaviour]"
---

# Write tests

A test is worth keeping when it fails for a real defect and passes for correct code. Everything below serves that.

## 1. Learn how this project tests

- Find the existing tests next to the code or in the test folder. Read two or three that cover similar code.
- Use what they use: the framework, the file naming, the helpers and fixtures, how they name tests, how they build data, how they fake the network, the clock and the file system.
- Find the command that runs one test file and the one that runs everything. Run an existing test first, so you know the setup works before you add to it.

Do not add a test framework, a mocking library or a new helper layer unless the project has none and the user agrees.

## 2. Decide what to test

Read the code under test and its callers, and write down the behaviour as the caller sees it. Then list the cases:

- The ordinary case, with a result you worked out by hand.
- The edges: empty, one item, the largest allowed, zero, negative, the boundary value and the one beside it.
- Bad input and every error the code promises: the right error, and nothing half done.
- Each branch that decides something: both sides of a condition, each case of an enum.
- For a bug: the exact input from the report.

Test behaviour, not the implementation. A test that repeats the code's own formula, or checks which private function was called, passes when the code is wrong and breaks when it is merely rearranged.

## 3. Write them

- One behaviour per test, named for what it shows: `an_expired_token_is_refused`, not `test2`.
- Arrange, act, assert, in that order, with the expected value written out as a literal.
- Keep each test independent: no order between tests, no shared state left behind, no real network, no sleeping. Control time and randomness instead of waiting for them.
- Fake only what is slow, external or not deterministic. A test where everything is faked tests the fakes.
- Assert on the outcome that matters, exactly. `is not None` and `does not throw` prove little.

## 4. Check that they can fail

Run the new tests. Then show that each one can fail: break the code under test for a moment (flip a condition, return early), see the test go red, and restore the code. A test you have never seen fail is not evidence.

If a new test fails against the current code, you may have found a defect. Do not change the test to match the code and do not change production code quietly: report the failure and ask.

## Report

List the tests you added and what each one shows, the command you ran and its result (counts, and the exact output of any failure), which cases you left out and why, and any defect the tests exposed.
