import re


def apply(work):
    for path in work.rglob("*"):
        if path.is_file() and path.suffix in (".py", ".md"):
            text = path.read_text(encoding="utf-8")
            new = re.sub(r"\bget_user_name\b", "fetch_user_name", text)
            if new != text:
                path.write_text(new, encoding="utf-8")
