"""Count the words of a text file.

    python wordcount.py FILE [--lines]
"""

import argparse
import re
import sys
from collections import Counter

WORD = re.compile(r"[A-Za-z]+(?:'[A-Za-z]+)?")


def words(text):
    return WORD.findall(text)


def positive(value):
    try:
        number = int(value)
    except ValueError:
        raise argparse.ArgumentTypeError(f"not a positive integer: {value}")
    if number < 1:
        raise argparse.ArgumentTypeError(f"not a positive integer: {value}")
    return number


def main(argv=None):
    parser = argparse.ArgumentParser(description="Count the words of a text file.")
    parser.add_argument("file")
    parser.add_argument("--lines", action="store_true", help="also print the number of lines")
    parser.add_argument("--top", type=positive, metavar="N", help="print the N most frequent words")
    args = parser.parse_args(argv)
    with open(args.file, encoding="utf-8") as handle:
        text = handle.read()
    print(f"words: {len(words(text))}")
    if args.lines:
        print(f"lines: {len(text.splitlines())}")
    if args.top:
        counts = Counter(word.lower() for word in words(text))
        for word, count in sorted(counts.items(), key=lambda item: (-item[1], item[0]))[: args.top]:
            print(f"{word} {count}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
