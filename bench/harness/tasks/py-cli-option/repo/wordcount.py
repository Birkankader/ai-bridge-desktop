"""Count the words of a text file.

    python wordcount.py FILE [--lines]
"""

import argparse
import re
import sys

WORD = re.compile(r"[A-Za-z]+(?:'[A-Za-z]+)?")


def words(text):
    return WORD.findall(text)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Count the words of a text file.")
    parser.add_argument("file")
    parser.add_argument("--lines", action="store_true", help="also print the number of lines")
    args = parser.parse_args(argv)
    with open(args.file, encoding="utf-8") as handle:
        text = handle.read()
    print(f"words: {len(words(text))}")
    if args.lines:
        print(f"lines: {len(text.splitlines())}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
