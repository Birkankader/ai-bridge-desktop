---
name: optimize-performance
description: Use when something is too slow or uses too much memory, or the user asks to make code faster. Measures first, finds where the time really goes, changes that one place and proves the gain with the same measurement.
argument-hint: "[what is slow]"
---

# Optimize performance

Never change code for speed on a guess. Measure, change one thing, measure again.

## 1. Define slow

- Get the case: which operation, with which data and size, on which machine, and how long it takes now. Get the target too: how fast is fast enough.
- Build a measurement you can repeat: a benchmark, a timed test, a script with a fixed input, a recorded request. It must be large enough to be stable and close enough to the real case to mean something.
- Run it several times and write down the numbers and their spread. This is the baseline. Use a release or production build unless the problem is in a debug build.

## 2. Find where the time goes

Use the profiler the language and platform offer (a sampling profiler, a flame graph, `EXPLAIN ANALYZE` for a query, the browser's performance panel, allocation tracking for memory). If there is none, time the stages with a monotonic clock.

Read the result from the top. Most of the time is usually in one or two places. Look there for:

- Work repeated that could be done once: inside a loop, per item, per request, per render.
- A worse algorithm than needed: a scan inside a scan, a list searched where a map or a set would do, sorting again and again.
- Round trips: a query per row, a request per item, a file opened per line, many small writes.
- Waiting: blocking calls in sequence that could run together, a lock held across slow work.
- Memory churn: copies of large data, building strings piece by piece, everything loaded when a stream would do.
- A missing index, or a query that cannot use the one it has.

## 3. Change one thing

Pick the change with the largest expected gain for the least risk, and make only that one. Prefer doing less work over doing the same work faster; prefer a better algorithm or fewer round trips over low-level tricks. A cache comes last: it needs a rule for when its content goes stale, and a size limit.

Keep the behaviour the same. Run the tests.

## 4. Measure again

Run the same measurement the same way. Keep the change if the gain is clear against the spread you saw; undo it if not. Then profile again: the next hot spot is often somewhere else. Stop when the target is met.

## Report

Give the baseline and the new numbers with how they were measured, what the cause was with `path:line`, what you changed, what it costs (memory, complexity, staleness), and what you tried and undid. If the target was not reached, say what the profile shows now.
