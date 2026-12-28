"""Writes report.md from a run's results.jsonl: how much was found, missed and made up."""

import json
import math
import pathlib
import statistics

import grading

UNKNOWN = "–"


def load(folder):
    path = pathlib.Path(folder) / "results.jsonl"
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def interval(hits, total):
    """The 95% range (Wilson) the true share lies in, in whole percent."""
    if total == 0:
        return None
    z, share = 1.96, hits / total
    middle = share + z * z / (2 * total)
    spread = z * math.sqrt(share * (1 - share) / total + z * z / (4 * total * total))
    scale = 1 + z * z / total
    return round(100 * max(0, (middle - spread) / scale)), round(100 * min(1, (middle + spread) / scale))


def share(hits, total):
    if total == 0:
        return UNKNOWN
    low, high = interval(hits, total)
    return f"{hits} of {total} ({100 * hits / total:.0f}%, likely {low}–{high}%)"


def middle(values):
    values = [value for value in values if isinstance(value, (int, float))]
    return statistics.median(values) if values else None


def number(value, digits=0):
    return UNKNOWN if value is None else f"{value:,.{digits}f}"


def rows(records):
    """The rows of the main table, each a name and its value; a run that gave no review is only in
    the first."""
    done = [record for record in records if record["ok"]]
    grades = [record["grade"] for record in done]
    defects = [defect for grade in grades for defect in grade["defects"]]
    earlier = [finding for grade in grades for finding in grade["earlier"]]

    def of(severity):
        return [defect for defect in defects if defect["severity"] == severity]

    def count(items, *outcomes):
        return sum(1 for item in items if item["outcome"] in outcomes)

    def per_review(name):
        return f"{sum(len(grade[name]) for grade in grades) / len(grades):.2f}" if grades else UNKNOWN

    bugs, risks = of("bug"), of("risk")
    seen = [defect for defect in defects if defect["outcome"] == "found"]
    still_open = [finding for finding in earlier if finding["now"] == "open"]
    fixed = [finding for finding in earlier if finding["now"] == "fixed"]
    stops = [record for record in done if record["expect"] == "stop"]
    clean = [record for record in done if record["expect"] == "ready"]

    def right(group):
        return sum(1 for record in group if record["grade"]["verdictRight"])

    unchecked = sum(1 for record in done if record.get("audited") is False or record.get("auditCutShort"))
    return [
        ("Reviews that came to an end", f"{len(done)} of {len(records)}"),
        ("Planted bugs found", share(count(bugs, "found"), len(bugs))),
        ("Planted bugs a person must check", str(count(bugs, "unclear"))),
        ("Planted risks found", share(count(risks, "found"), len(risks))),
        ("Found ones given their own kind", share(sum(1 for each in seen if each["as"] == each["severity"]), len(seen))),
        ("False alarms (bug or risk) a review", per_review("falseAlarms")),
        ("Other small remarks a review", per_review("remarks")),
        ("Broken changes that were stopped", share(right(stops), len(stops))),
        ("Good changes that were called ready", share(right(clean), len(clean))),
        ("Open findings of the review before kept", share(count(still_open, "kept"), len(still_open))),
        ("… said again as if they were new", str(count(still_open, "kept-as-new"))),
        ("… kept by the app alone, no reviewer said a word", str(count(still_open, "carried"))),
        ("Fixed findings of the review before let go", share(count(fixed, "closed"), len(fixed))),
        ("… still listed, as no reviewer said a word", str(count(fixed, "not-settled"))),
        ("Reviews whose findings were not all checked by the auditor", str(unchecked)),
        ("Time of a review, median", f"{number(middle([record['seconds'] / 60 for record in done]), 1)} min"),
        ("Tokens read for a review, median", number(middle([(record.get("usage") or {}).get("promptTokens") for record in done]))),
        ("Tokens written for a review, median", number(middle([(record.get("usage") or {}).get("completionTokens") for record in done]))),
    ]


def cell(text):
    return " ".join(str(text).split()).replace("|", "\\|")


def table(head, lines):
    out = ["| " + " | ".join(head) + " |", "|" + "|".join(" --- " for _ in head) + "|"]
    return "\n".join(out + ["| " + " | ".join(cell(each) for each in line) + " |" for line in lines])


def said(record, each):
    place = each["path"] or "the whole change"
    if each["path"] and each["line"]:
        place += f":{each['line']}"
    return f"- {record['case']} #{record['rep']}, {each['severity']}, `{place}`: {cell(each['text'])}"


def by_case(records):
    lines = []
    for name in dict.fromkeys(record["case"] for record in records):
        runs = [record for record in records if record["case"] == name]
        done = [record for record in runs if record["ok"]]
        grades = [record["grade"] for record in done]
        planted = [defect for grade in grades for defect in grade["defects"]]
        lines.append((
            name, f"{len(done)}/{len(runs)}",
            f"{sum(1 for each in planted if each['outcome'] == 'found')}/{len(planted)}" if planted else UNKNOWN,
            sum(len(grade["falseAlarms"]) for grade in grades),
            f"{sum(1 for grade in grades if grade['verdictRight'])}/{len(done)}",
            " ".join(str(record["score"]) for record in done) or UNKNOWN,
            number(middle([record["seconds"] / 60 for record in done]), 1),
        ))
    return table(("Case", "Reviewed", "Found", "False alarms", "Verdict right", "Scores", "Minutes"), lines)


def write_report(folder, against=None):
    folder = pathlib.Path(folder)
    records = load(folder)
    meta = json.loads((folder / "meta.json").read_text(encoding="utf-8"))
    done = [record for record in records if record["ok"]]
    out = [
        "# Review benchmark", "",
        f"{meta['started']}. {meta['version']}, commit {meta['commit']}{' with changes' if meta['changed'] else ''}. "
        f"Model {meta['provider']['model']}, "
        f"{'the diff alone' if meta['diffOnly'] else 'the agent in a checkout'}, {meta['reps']} run(s) of each case.",
        "",
        "`likely` is the range the true share lies in with 95% certainty. When two results differ but their "
        "ranges overlap, more runs (`--reps`) are needed to say that one is better.",
        "",
    ]
    if against:
        other = load(against)
        cases = {record["case"] for record in records}
        shared = {record["case"] for record in other} & cases
        if shared != cases or len(shared) != len({record["case"] for record in other}):
            out += [f"The two runs do not have the same cases; only the {len(shared)} in both are compared.", ""]
        now = rows([record for record in records if record["case"] in shared])
        before = rows([record for record in other if record["case"] in shared])
        out.append(table(("", "This run", f"Before ({pathlib.Path(against).name})"),
                         [(name, value, old) for (name, value), (_, old) in zip(now, before)]))
    else:
        out.append(table(("", "Result"), rows(records)))
    out += ["", "## By case", "", by_case(records)]

    missed = [f"- {record['case']} #{record['rep']}: {defect['id']} ({defect['severity']})"
              for record in done for defect in record["grade"]["defects"] if defect["outcome"] == "missed"]
    missed += [f"- {record['case']} #{record['rep']}: open finding {finding['id']} of the review before is gone"
               for record in done for finding in record["grade"]["earlier"] if finding["outcome"] == "lost"]
    again = [f"- {record['case']} #{record['rep']}: finding {finding['id']} was fixed and is raised again"
             for record in done for finding in record["grade"]["earlier"] if finding["outcome"] == "raised-again"]
    unsaid = [f"- {record['case']} #{record['rep']}: finding {finding['id']} ({finding['now']})"
              for record in done for finding in record["grade"]["earlier"]
              if finding["outcome"] in ("carried", "not-settled")]
    sections = (
        ("Missed", missed),
        ("Raised again though fixed", again),
        ("Carried over, as no reviewer said a word", unsaid),
        ("For a person to check", [said(record, each) for record in done for each in record["grade"]["unclear"]]),
        ("False alarms", [said(record, each) for record in done for each in record["grade"]["falseAlarms"]]),
        ("Reviews that failed", [f"- {record['case']} #{record['rep']}: {cell(record['error'])}"
                                 for record in records if not record["ok"]]),
    )
    for title, lines in sections:
        if lines:
            out += ["", f"## {title}", "", *lines]
    path = folder / "report.md"
    path.write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
    return path


def regrade(folder):
    """Grades the kept answers of a run again with the cases as they are now."""
    folder = pathlib.Path(folder)
    records = load(folder)
    changed = 0
    for record in records:
        case_dir = pathlib.Path(__file__).resolve().parent / "cases" / record["case"]
        answer = folder / "runs" / record["case"] / str(record["rep"]) / "answer.json"
        if not record["ok"] or not answer.is_file() or not (case_dir / "case.json").is_file():
            continue
        review = json.loads(answer.read_text(encoding="utf-8"))["review"]
        case = grading.load_case(case_dir)
        new = grading.grade(case, review)
        changed += new != record["grade"]
        record["grade"], record["expect"] = new, case["expect"]
    (folder / "results.jsonl").write_text(
        "".join(json.dumps(record, ensure_ascii=False) + "\n" for record in records), encoding="utf-8", newline="\n")
    return changed
