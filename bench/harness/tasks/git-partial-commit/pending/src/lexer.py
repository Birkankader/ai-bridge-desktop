"""Split arithmetic expressions into tokens."""


def tokens(text):
    """Numbers (with decimals) and the operators + - * / ( )."""
    out = []
    number = ""
    for ch in text:
        if ch.isdigit() or (ch == "." and "." not in number):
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
