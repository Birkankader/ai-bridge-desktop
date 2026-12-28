"""python -m importer.cli customers.db shop.csv"""

import sqlite3
import sys

from importer.run import import_file


def main(database, path):
    connection = sqlite3.connect(database)
    try:
        print(f"{import_file(connection, path)} customers imported.")
    finally:
        connection.close()


if __name__ == "__main__":
    main(*sys.argv[1:])
