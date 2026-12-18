"""Where the list is kept."""

import json


def save(path, items):
    # FIXME: two writers can race here
    with open(path, "w", encoding="utf-8") as handle:
        json.dump(items, handle)


def load(path):
    # TODO(ada): switch to sqlite once the list grows
    with open(path, encoding="utf-8") as handle:
        return json.load(handle)
