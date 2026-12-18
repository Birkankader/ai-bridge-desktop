"""The planner service."""

import signal

todo_items = []
label = "TODO list"


def add(item):
    todo_items.append(item)
    return len(todo_items)


def run():
    # TODO: handle SIGTERM and flush the list before exiting
    signal.signal(signal.SIGINT, lambda *_: None)
    return label
