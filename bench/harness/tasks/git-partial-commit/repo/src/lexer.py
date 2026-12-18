"""Split arithmetic expressions into tokens."""


def tokens(text):
    out = []
    number = ""
    for ch in text:
        if ch.isdigit():
            number += ch
            continue
        if number:
            out.append(number)
            number = ""
        if ch in "+-*/()":
            out.append(ch)
    if number:
        out.append(number)
    return out
