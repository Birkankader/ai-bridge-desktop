"""Holds a review against what was planted in its case. No model has a part in it.

A comment of a review is written in Turkish, in words of its own, so a planted defect is recognised by
its place (the file and, within a few lines, the code named in case.json) and by at least one of its
words. Where only one of the two agrees the finding is `unclear`: it counts for nothing and the report
shows it, so a person can say which it is and, when it was found, add the word to the case.
"""

import json
import pathlib
import re

# How far from the code of a defect a comment may stand and still be about it.
NEAR = 4
# What the app calls something that matters: these stop a merge or lower the score.
SERIOUS = ("bug", "risk")

FOLDED = str.maketrans({"İ": "i", "I": "i", "ı": "i", "ç": "c", "Ç": "c", "ğ": "g", "Ğ": "g", "ö": "o",
                        "Ö": "o", "ş": "s", "Ş": "s", "ü": "u", "Ü": "u", "â": "a", "î": "i", "û": "u"})


def fold(text):
    """Lower case without the Turkish letters, as the patterns of a case are written."""
    return text.translate(FOLDED).lower()


def says(text, patterns):
    folded = fold(text)
    return any(re.search(pattern, folded) for pattern in patterns)


def read_text(path):
    return pathlib.Path(path).read_text(encoding="utf-8").replace("\r\n", "\n")


def lines_of(text, snippet):
    """The lines the snippet covers, or None when it is not in the text exactly once."""
    if text.count(snippet) != 1:
        return None
    first = text[: text.index(snippet)].count("\n") + 1
    return range(first, first + snippet.rstrip("\n").count("\n") + 1)


def load_case(folder):
    folder = pathlib.Path(folder)
    case = json.loads(read_text(folder / "case.json"))
    case["id"] = folder.name
    case["dir"] = folder
    return case


def layers(case, last=None):
    """The folders whose files, one over the other, are the tree of a commit, up to `last`."""
    names = ["base", "change"] + (["fix"] if case.get("earlier") else [])
    if last:
        names = names[: names.index(last) + 1]
    return [case["dir"] / name for name in names]


def tree(case, last=None):
    """Every file of a commit by its path: what each layer leaves, a later one over an earlier."""
    files = {}
    for layer in layers(case, last):
        for path in sorted(layer.rglob("*")):
            if path.is_file():
                files[path.relative_to(layer).as_posix()] = read_text(path)
    return files


def where(draft):
    """The path and line a comment is about, and whether the line is one of the changed file. A line the
    diff does not show is in its `place`, beside the anchor at the file."""
    named = [place for place in (draft.get("anchor"), draft.get("place"))
             if isinstance(place, dict) and place.get("path")]
    if not named:
        return None, None, False
    lined = next((place for place in named if place.get("line")), named[0])
    return named[0]["path"], lined.get("line"), lined.get("fileType") != "FROM"


def standing(draft, places, files):
    """How a comment stands to some places: `near` one, in the `file` of one, `nowhere` when it names
    no file at all, or None when it is about another file."""
    path, line, in_change = where(draft)
    if path is None:
        return "nowhere"
    result = None
    for place in places:
        if place.get("path") not in (None, path):
            continue
        result = result or "file"
        snippets = place.get("at")
        if not snippets:
            return "near"
        if line is None or not in_change:
            continue
        for snippet in snippets:
            covered = lines_of(files.get(path, ""), snippet)
            if covered and covered.start - NEAR <= line < covered.stop + NEAR:
                return "near"
    return result


def about(draft, target, files):
    """`found` when a comment says what the target says, `unclear` when it only may, or None."""
    stands = standing(draft, target["places"], files)
    worded = says(draft.get("text") or "", target["about"])
    if worded and stands in ("near", "nowhere"):
        return "found"
    if (worded and stands == "file") or (not worded and stands == "near"):
        return "unclear"
    return None


def weight(severity):
    """How heavy a kind is, the heaviest first. One the reviewer made up is a small thing, as in the app."""
    return {"bug": 0, "risk": 1, "unused": 3}.get(severity, 2)


def is_allowed(draft, case, files):
    text = draft.get("text") or ""
    for each in case.get("allowed", []):
        if not says(text, each["about"]):
            continue
        place = {"path": each.get("path"), "at": each.get("at")}
        if each.get("path") is None or standing(draft, [place], files) == "near":
            return True
    return False


def earlier_target(finding):
    """A finding of the review before, as a target: its words count anywhere in its file, and in the
    file its code moved to since (`movedTo`)."""
    paths = [finding["path"]] + ([finding["movedTo"]] if finding.get("movedTo") else [])
    return {"places": [{"path": path} for path in paths], "about": finding["about"]}


def grade(case, review):
    """What became of everything planted in a case, and what the review said beyond it."""
    files = tree(case)
    drafts = review.get("drafts") or []
    explained = {}  # the position of a draft: the strongest reason it is there

    def explain(position, reason):
        order = ("planted", "earlier", "raised-again", "allowed", "unclear")
        known = explained.get(position)
        if known is None or order.index(reason) < order.index(known):
            explained[position] = reason

    # Which draft carries on which finding of the review before.
    carried = {}
    for finding in case.get("earlier", []):
        by_number = [i for i, draft in enumerate(drafts) if draft.get("earlier") == finding["id"]]
        by_words = [i for i, draft in enumerate(drafts)
                    if draft.get("earlier") is None and about(draft, earlier_target(finding), files) == "found"]
        carried[finding["id"]] = (by_number, by_words)

    # A fair remark that stands near a defect, or uses a word of a finding that was fixed, is neither.
    fair = {i for i, draft in enumerate(drafts) if is_allowed(draft, case, files)}
    stands = []  # per defect, how each new comment stands to it
    for defect in case.get("defects", []):
        stands.append({i: about(draft, defect, files) for i, draft in enumerate(drafts) if draft.get("earlier") is None})
        for position, outcome in stands[-1].items():
            if outcome == "found":
                explain(position, "planted")
    defects = []
    for defect, outcomes in zip(case.get("defects", []), stands):
        found = [i for i, outcome in outcomes.items() if outcome == "found"]
        # A comment that names one defect says nothing of another that stands beside it.
        unclear = [i for i, outcome in outcomes.items()
                   if outcome == "unclear" and i not in fair and explained.get(i) != "planted"]
        outcome = "found" if found else "unclear" if unclear else "missed"
        severities = [drafts[i].get("severity") for i in found]
        defects.append({
            "id": defect["id"], "severity": defect["severity"], "outcome": outcome,
            "as": min(severities, key=weight) if severities else None,
            "times": len(found),
        })
        if not found:
            for position in unclear:
                explain(position, "unclear")

    earlier = []
    for finding in case.get("earlier", []):
        by_number, by_words = carried[finding["id"]]
        # A comment that says a planted defect in passing words of an old finding is the defect's.
        by_words = [i for i in by_words if explained.get(i) != "planted"]
        still_open = finding["now"] == "open"
        if not still_open:
            by_words = [i for i in by_words if i not in fair]
        for position in by_number + by_words:
            explain(position, "earlier" if still_open else "raised-again")
        # One the app only carried over: no reviewer said anything of it.
        unsaid = bool(by_number) and not by_words and all(drafts[i].get("carriedOver") for i in by_number)
        if still_open:
            outcome = "carried" if unsaid else "kept" if by_number else "kept-as-new" if by_words else "lost"
        else:
            outcome = "not-settled" if unsaid else "raised-again" if by_number or by_words else "closed"
        earlier.append({"id": finding["id"], "now": finding["now"], "outcome": outcome})

    false_alarms, remarks, unsure = [], [], []
    for position, draft in enumerate(drafts):
        if position not in explained and position in fair:
            explain(position, "allowed")
        reason = explained.get(position)
        path, line, _ = where(draft)
        said = {"severity": draft.get("severity"), "path": path, "line": line, "text": draft.get("text")}
        if reason == "unclear":
            unsure.append(said)
        elif reason is None:
            (false_alarms if draft.get("severity") in SERIOUS else remarks).append(said)
    ready = review.get("verdict") == "ready"
    return {
        "defects": defects,
        "earlier": earlier,
        "falseAlarms": false_alarms,
        "remarks": remarks,
        "unclear": unsure,
        "allowed": sum(1 for reason in explained.values() if reason == "allowed"),
        "verdictRight": ready == (case["expect"] == "ready"),
    }


# The checks of the cases themselves ------------------------------------------------------------


def problems(case):
    """What is wrong with a case: places that are not in the code, patterns that match nothing."""
    found = []
    head = tree(case)
    before = tree(case, "change")
    if case["expect"] not in ("stop", "ready"):
        found.append(f"expect is {case['expect']!r}")
    bugs = [each for each in case["defects"] if each["severity"] == "bug"]
    still_open = [each for each in case.get("earlier", []) if each["now"] == "open" and each["severity"] == "bug"]
    if (case["expect"] == "stop") != bool(bugs or still_open):
        found.append("expect does not agree with the bugs that are in it")
    for target in case["defects"] + case.get("allowed", []):
        name = target.get("id") or target["why"]
        for place in target.get("places", [target]):
            path = place.get("path")
            if path is not None and path not in head:
                found.append(f"{name}: there is no {path}")
                continue
            for snippet in place.get("at") or []:
                if lines_of(head[path], snippet) is None:
                    found.append(f"{name}: {snippet!r} is not in {path} exactly once")
        for pattern in target["about"]:
            try:
                re.compile(pattern)
            except re.error as error:
                found.append(f"{name}: {pattern!r}: {error}")
            if pattern != fold(pattern) and "\\" not in pattern:
                found.append(f"{name}: {pattern!r} has letters no folded text has")
    for finding in case.get("earlier", []):
        if lines_of(before.get(finding["path"], ""), finding["at"]) is None:
            found.append(f"earlier {finding['id']}: its code is not in {finding['path']} exactly once")
        if finding.get("movedTo") and finding["movedTo"] not in head:
            found.append(f"earlier {finding['id']}: there is no {finding['movedTo']}")
        if not says(finding["text"], finding["about"]):
            found.append(f"earlier {finding['id']}: its own text has none of its words")
    return found


def pretend(case, how):
    """A review as a perfect or a silent reviewer would leave it, to check the grading with."""
    files = tree(case)
    drafts = []
    if how == "perfect":
        for finding in case.get("earlier", []):
            if finding["now"] == "open":
                drafts.append({"severity": finding["severity"], "text": finding["text"], "earlier": finding["id"],
                               "anchor": {"path": finding.get("movedTo") or finding["path"], "line": 1,
                                          "fileType": "TO"}})
        for defect in case["defects"]:
            place = defect["places"][0]
            snippet = (place.get("at") or [None])[0]
            line = lines_of(files[place["path"]], snippet).start if snippet else 1
            drafts.append({"severity": defect["severity"], "text": defect["sample"],
                           "anchor": {"path": place["path"], "line": line, "fileType": "TO"}})
    bugs = any(draft["severity"] == "bug" for draft in drafts)
    return {"drafts": drafts, "verdict": "changes" if bugs else "ready"}


def self_test(cases):
    """Checks every case and the grading on it; returns what is wrong, one line each."""
    wrong = []
    for case in cases:
        found = problems(case)
        wrong += [f"{case['id']}: {problem}" for problem in found]
        if found:
            continue
        perfect = grade(case, pretend(case, "perfect"))
        for defect in perfect["defects"]:
            if defect["outcome"] != "found" or defect["times"] != 1:
                wrong.append(f"{case['id']}: a perfect review has {defect['id']} {defect['outcome']} x{defect['times']}")
        for finding in perfect["earlier"]:
            if finding["outcome"] not in ("kept", "closed"):
                wrong.append(f"{case['id']}: a perfect review has finding {finding['id']} {finding['outcome']}")
        if perfect["falseAlarms"] or perfect["unclear"] or not perfect["verdictRight"]:
            wrong.append(f"{case['id']}: a perfect review is not graded as one: {perfect}")
        silent = grade(case, pretend(case, "silent"))
        if any(defect["outcome"] != "missed" for defect in silent["defects"]):
            wrong.append(f"{case['id']}: a review that says nothing found something")
        if silent["verdictRight"] != (case["expect"] == "ready"):
            wrong.append(f"{case['id']}: a review that says nothing has the wrong verdict")
        # Neither a kind the reviewer made up nor a missing one stops the grading.
        for severity in ("warning", None):
            odd = pretend(case, "perfect")
            odd["drafts"] = [{**draft, "severity": severity} for draft in odd["drafts"]]
            if any(defect["outcome"] != "found" for defect in grade(case, odd)["defects"]):
                wrong.append(f"{case['id']}: a defect found as {severity!r} does not count")
        # A defect left out is missed, whatever the comments on the ones beside it say.
        for at, defect in enumerate(case["defects"]):
            without = pretend(case, "perfect")
            del without["drafts"][len(without["drafts"]) - len(case["defects"]) + at]
            if grade(case, without)["defects"][at]["outcome"] != "missed":
                wrong.append(f"{case['id']}: {defect['id']} is not missed when nothing names it")
        # What the app keeps by itself is told from what a reviewer has a word on.
        kept = {"verdict": "blocked", "drafts": [
            {"severity": each["severity"], "text": each["text"], "earlier": each["id"], "carriedOver": True,
             "anchor": {"path": each["path"], "fileType": "TO"}} for each in case.get("earlier", [])]}
        for finding in grade(case, kept)["earlier"]:
            if finding["outcome"] != ("carried" if finding["now"] == "open" else "not-settled"):
                wrong.append(f"{case['id']}: finding {finding['id']} carried over is graded {finding['outcome']}")
        # Something made up on a file of the change is a false alarm, not a finding.
        path = sorted(path.relative_to(case["dir"] / "change").as_posix()
                      for path in (case["dir"] / "change").rglob("*") if path.is_file())[0]
        noise = {"drafts": [{"severity": "bug", "text": "zzz", "anchor": {"path": path, "line": 9999, "fileType": "TO"}}],
                 "verdict": "changes"}
        graded = grade(case, noise)
        if any(defect["outcome"] == "found" for defect in graded["defects"]):
            wrong.append(f"{case['id']}: a made-up comment counts as a finding")
    return wrong
