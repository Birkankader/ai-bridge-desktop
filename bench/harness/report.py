"""Turn results.jsonl into report.md: pass rates with their uncertainty, time, tokens, per task."""

import json
import math
import pathlib
import statistics

LABELS = {"aib": "AI Bridge", "opencode": "OpenCode"}


def wilson(passed, total, z=1.96):
    """The 95% Wilson interval of a pass rate, as percentages."""
    if total == 0:
        return 0.0, 0.0
    p = passed / total
    denominator = 1 + z * z / total
    centre = (p + z * z / (2 * total)) / denominator
    spread = z * math.sqrt(p * (1 - p) / total + z * z / (4 * total * total)) / denominator
    return 100 * max(0.0, centre - spread), 100 * min(1.0, centre + spread)


def median(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def mean(values):
    values = [v for v in values if v is not None]
    return statistics.fmean(values) if values else None


def fmt(value, digits=0, suffix=""):
    if value is None:
        return "–"
    if digits == 0:
        return f"{value:,.0f}{suffix}"
    return f"{value:,.{digits}f}{suffix}"


def load(results_dir):
    path = pathlib.Path(results_dir) / "results.jsonl"
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
    meta_path = pathlib.Path(results_dir) / "meta.json"
    meta = json.loads(meta_path.read_text(encoding="utf-8")) if meta_path.is_file() else {}
    return rows, meta


def run_cost(row, prices):
    """Dollars of one run at prices per million tokens: input, output, cache read, cache write."""
    if not prices:
        return None
    price_in, price_out, price_read, price_write = prices
    cached = row["cachedTokens"]
    written = row.get("cacheWriteTokens", 0)
    fresh = max(row["inputTokens"] - cached - written, 0)
    return (fresh * price_in + cached * price_read + written * price_write + row["outputTokens"] * price_out) / 1e6


def summarize(rows, prices=None):
    passed = sum(1 for row in rows if row["passed"])
    costs = [run_cost(row, prices) for row in rows] if prices else []
    total = len(rows)
    tokens = [row["inputTokens"] + row["outputTokens"] for row in rows]
    return {
        "passed": passed,
        "total": total,
        "rate": 100 * passed / total if total else 0,
        "ci": wilson(passed, total),
        "medianSeconds": median([row["seconds"] for row in rows]),
        "totalSeconds": sum(row["seconds"] for row in rows),
        "medianSecondsPassed": median([row["seconds"] for row in rows if row["passed"]]),
        "medianTokens": median(tokens),
        "totalInput": sum(row["inputTokens"] for row in rows),
        "totalCached": sum(row["cachedTokens"] for row in rows),
        "totalWritten": sum(row.get("cacheWriteTokens", 0) for row in rows),
        "totalCost": sum(costs) if costs else None,
        "medianCost": median(costs) if costs else None,
        "costPerPass": sum(costs) / passed if costs and passed else None,
        "totalOutput": sum(row["outputTokens"] for row in rows),
        "meanRequests": mean([row["requests"] for row in rows]),
        "meanToolCalls": mean([row["toolCalls"] for row in rows]),
        "timeouts": sum(1 for row in rows if row["timedOut"]),
        "harnessErrors": sum(1 for row in rows if row.get("status") not in ("completed",) and not row["timedOut"]),
    }


def write_report(results_dir):
    rows, meta = load(results_dir)
    harnesses = [h for h in ("aib", "opencode") if any(row["harness"] == h for row in rows)]
    tasks = sorted({row["task"] for row in rows}, key=lambda t: meta.get("taskOrder", []).index(t)
                   if t in meta.get("taskOrder", []) else 999)
    by = {(row["harness"], row["task"]): [] for row in rows}
    for row in rows:
        by[(row["harness"], row["task"])].append(row)

    lines = ["# Harness benchmark: AI Bridge and OpenCode", ""]
    provider = meta.get("provider", {})
    lines += [
        f"- Date: {meta.get('started', '–')}, {len(tasks)} tasks, {meta.get('reps', '–')} runs of each task per harness",
        f"- Model: `{provider.get('model', '–')}` ({provider.get('protocol', '–')}, reasoning effort "
        f"{provider.get('reasoningEffort') or 'not sent'}), side model `{provider.get('sideModel', '–')}`, from {provider.get('source', '–')}",
    ]
    for harness in harnesses:
        lines.append(f"- {LABELS[harness]}: {meta.get('versions', {}).get(harness, '–')}")
    lines += [
        f"- Machine: {meta.get('machine', '–')}",
        "- Both run in a home of their own with no approvals; AI Bridge's commands run outside its sandbox.",
        *([f"- {meta['jobs']} runs at a time, each in a home of its own: a run's time includes the others' load."]
          if meta.get("jobs", 1) > 1 else []),
        "",
        "## Summary",
        "",
        "| | " + " | ".join(LABELS[h] for h in harnesses) + " |",
        "|---|" + "---:|" * len(harnesses),
    ]
    prices = meta.get("prices")
    sums = {h: summarize([row for row in rows if row["harness"] == h], prices) for h in harnesses}

    def row(label, render):
        lines.append(f"| {label} | " + " | ".join(render(sums[h]) for h in harnesses) + " |")

    row("Passed", lambda s: f"{s['passed']}/{s['total']} ({s['rate']:.0f}%)")
    row("95% interval", lambda s: f"{s['ci'][0]:.0f}–{s['ci'][1]:.0f}%")
    row("Median time per run", lambda s: fmt(s["medianSeconds"], 1, " s"))
    row("Median time of a passing run", lambda s: fmt(s["medianSecondsPassed"], 1, " s"))
    row("Total time", lambda s: fmt(s["totalSeconds"] / 60, 1, " min"))
    row("Median tokens per run (in + out)", lambda s: fmt(s["medianTokens"]))
    row("Input tokens, total", lambda s: fmt(s["totalInput"]))
    row("of which cached", lambda s: f"{fmt(s['totalCached'])} ({100 * s['totalCached'] / s['totalInput']:.0f}%)" if s["totalInput"] else "–")
    row("written to the cache", lambda s: fmt(s["totalWritten"]))
    row("Output tokens, total", lambda s: fmt(s["totalOutput"]))
    if prices:
        row("Cost, total (estimated)", lambda s: f"${s['totalCost']:.2f}")
        row("Cost per run, median", lambda s: f"${s['medianCost']:.3f}")
        row("Cost per passed task", lambda s: f"${s['costPerPass']:.3f}" if s["costPerPass"] is not None else "–")
    row("Model requests per run, mean", lambda s: fmt(s["meanRequests"], 1))
    row("Tool calls per run, mean", lambda s: fmt(s["meanToolCalls"], 1))
    row("Timed out", lambda s: str(s["timeouts"]))
    row("Ended with an error", lambda s: str(s["harnessErrors"]))

    lines += ["", "## Per task", "",
              "Passed runs, median seconds and median tokens (input + output) per run.", "",
              "| Task | " + " | ".join(f"{LABELS[h]} passed | s | tokens" for h in harnesses) + " |",
              "|---|" + "---:|---:|---:|" * len(harnesses)]
    for task in tasks:
        cells = []
        for h in harnesses:
            runs = by.get((h, task), [])
            cells += [f"{sum(r['passed'] for r in runs)}/{len(runs)}",
                      fmt(median([r["seconds"] for r in runs]), 1),
                      fmt(median([r["inputTokens"] + r["outputTokens"] for r in runs]))]
        lines.append(f"| {task} | " + " | ".join(cells) + " |")

    if len(harnesses) == 2:
        a, b = harnesses
        wins = {a: [], b: []}
        for task in tasks:
            pa = sum(r["passed"] for r in by.get((a, task), []))
            pb = sum(r["passed"] for r in by.get((b, task), []))
            if pa > pb:
                wins[a].append(task)
            elif pb > pa:
                wins[b].append(task)
        lines += ["", "## Where they differ", ""]
        for h in harnesses:
            lines.append(f"- {LABELS[h]} passed more often: " + (", ".join(wins[h]) if wins[h] else "none"))

    failures = [r for r in rows if not r["passed"]]
    if failures:
        lines += ["", "## Failed runs", "", "| Task | Harness | Run | Why |", "|---|---|---:|---|"]
        for r in failures:
            why = ("timed out" if r["timedOut"] else r["reason"]).replace("|", "\\|").replace("\n", " ")
            lines.append(f"| {r['task']} | {LABELS[r['harness']]} | {r['rep']} | {why[:160]} |")

    lines += [
        "",
        "## How to read this",
        "",
        "- A run passes when the task's hidden checks pass on the files the agent left (and, for",
        "  questions, on its last answer). The checks never look at which tools were used.",
        "- Input tokens count everything sent to the model, cached parts included; each harness's",
        "  own usage numbers are used. Output tokens include reasoning for both: OpenCode reports",
        "  it apart from its output and it is added here.",
        "- Cost is estimated from each run's own token counts at the prices given with `--prices`",
        "  (input not read from the cache, cache reads, cache writes and output), the same for both.",
        "- With few runs per task the intervals are wide: a difference inside them is not evidence.",
        "- Raw output of every run is under runs/<task>/<harness>-<n>/.",
    ]
    out = pathlib.Path(results_dir) / "report.md"
    out.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return out
