import re

FILES = ["main.py", "storage.py", "app.js", "style.css", "lib.rs", "ci.yml"]


def verify(ctx):
    ctx.check(ctx.unchanged_tree(), "files were changed")
    total = ctx.answer_field("TOTAL")
    ctx.check(total is not None, "the answer has no TOTAL line")
    ctx.check(total == "7", f"TOTAL is {total}, expected 7")
    for name in FILES:
        ctx.check(name in ctx.answer, f"the answer does not list {name}")
