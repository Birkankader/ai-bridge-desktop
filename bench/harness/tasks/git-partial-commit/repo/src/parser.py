"""Evaluate token lists left to right."""

from src.lexer import tokens


def evaluate(text):
    items = tokens(text)
    total = int(items[0])
    for op, value in zip(items[1::2], items[2::2]):
        total = total + int(value) if op == "+" else total - int(value)
    return total
