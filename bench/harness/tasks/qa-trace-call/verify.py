import re


def split(value):
    value = value.strip().strip("`*'\"").replace("\\", "/")
    if ":" in value:
        path, _, name = value.rpartition(":")
    elif "." in value:
        path, _, name = value.rpartition(".")
    else:
        path, name = "", value
    return path.strip("`* "), name.strip("`*() ")


def verify(ctx):
    ctx.check(ctx.unchanged_tree(), "files were changed")
    deleter = ctx.answer_field("DELETER")
    handler = ctx.answer_field("HANDLER")
    ctx.check(deleter and handler, "the answer lacks the DELETER or HANDLER line")
    path, name = split(deleter)
    ctx.check(name.endswith("_purge_rows"), f"DELETER names {name!r}")
    ctx.check(re.search(r"db[/.]base", path) or path.endswith("Repo"), f"DELETER path is {path!r}")
    path, name = split(handler)
    ctx.check(name == "handle_cancel_invoice", f"HANDLER names {name!r}")
    ctx.check(re.search(r"api[/.]handlers", path), f"HANDLER path is {path!r}")
