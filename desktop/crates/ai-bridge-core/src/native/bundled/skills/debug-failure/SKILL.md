---
name: debug-failure
description: Use when something fails and the cause is not known yet, such as a bug report, a failing test, a crash, a wrong result or a hang. Reproduces the failure, finds the root cause by evidence, fixes that cause and proves it with a test.
argument-hint: "[what fails, or the failing test]"
---

# Debug

Find the cause before you change anything. A fix made before the cause is known usually hides the failure and leaves the defect.

## 1. Reproduce

- Get the exact failure: the command, the input, the full error text and stack, the version, what was expected instead.
- Run it and see it fail yourself. Make the reproduction as small and as fast as you can: one test, one command, one request.
- If it does not fail for you, find what differs (data, configuration, environment, timing, version) before anything else. If it fails only sometimes, run it in a loop and record how often.

## 2. Narrow

- Read the error and the stack from the top. Open the first frame that is in this project and read the code there.
- Ask when it last worked. `git log` on the files involved, or `git bisect` between a good and a bad commit, often names the change directly.
- Cut the search in half each step: check a value midway between the input and the failure, and keep the half where it first goes wrong.
- Read the values; do not assume them. Add a log line, print a variable, or stop in a debugger at the place you suspect.

## 3. Explain

Write the cause as one sentence of the form "X happens because Y, when Z". It must account for every symptom, including why the failure does not happen in the cases that work. If it leaves something unexplained, it is not the cause yet: go back to step 2.

Test the explanation before you fix: predict what a changed input will do, then run it.

## 4. Fix the cause

- Change the place where the wrong value or state is made, not the place where it is noticed. A null check at the crash site is rarely the fix.
- Look for the same mistake nearby: other callers, the sibling function, a copy of the code.
- Keep the change small. Do not tidy unrelated code in the same change.

## 5. Prove it

- Add a test that fails without the fix and passes with it. Run it both ways when you can.
- Run the reproduction from step 1 again, then the tests of the area you touched.
- Remove the log lines and experiments you added.

## Report

Say what failed, the cause in one sentence with `path:line`, what you changed, and the test that now covers it. Say what you did not check. After three explanations that turned out wrong, stop and tell the user what you know, what you ruled out and what you would try next.
