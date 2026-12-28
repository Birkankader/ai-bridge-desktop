"""python -m importer.cli customers.db shop.csv"""

import sqlite3
import sys

from importer.run import BadFile, import_file


def main(database, path):
    connection = sqlite3.connect(database)
    try:
        print(f"{import_file(connection, path)} customers imported.")
    except BadFile as bad:
        print("Nothing was imported:", *bad.problems, sep="\n  ", file=sys.stderr)
        return 1
    finally:
        connection.close()
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
