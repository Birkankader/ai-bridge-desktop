"""Command line: python -m shop.cli <user id>"""

import sys

from shop.users import get_user_name as lookup


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    print(lookup(int(argv[0])))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
