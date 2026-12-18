"""Builders for the everyday statements: put a row in, change rows, take rows out, read rows."""

import re

_IDENTIFIER = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def _check(name):
    if not _IDENTIFIER.match(name):
        raise ValueError(f"not a plain table or column name: {name!r}")
    return name


def insert_row(conn, table, values):
    """INSERT one row into `table`; `values` maps column to value. Returns the new row id."""
    columns = [_check(column) for column in values]
    marks = ", ".join("?" for _ in columns)
    sql = f"INSERT INTO {_check(table)} ({', '.join(columns)}) VALUES ({marks})"
    return conn.execute(sql, [values[column] for column in columns]).lastrowid


def update_rows(conn, table, values, where, params=()):
    """UPDATE the rows of `table` that match `where`; returns how many changed."""
    assignments = ", ".join(f"{_check(column)} = ?" for column in values)
    sql = f"UPDATE {_check(table)} SET {assignments} WHERE {where}"
    return conn.execute(sql, [*values.values(), *params]).rowcount


def delete_rows(conn, table, where, params=()):
    """DELETE the rows of `table` that match `where`; returns how many went."""
    return conn.execute(f"DELETE FROM {_check(table)} WHERE {where}", params).rowcount


def select_rows(conn, table, where="1", params=(), order_by="id", limit=None):
    """The rows of `table` that match `where`, as a list."""
    sql = f"SELECT * FROM {_check(table)} WHERE {where} ORDER BY {order_by}"
    if limit is not None:
        sql += f" LIMIT {int(limit)}"
    return conn.execute(sql, params).fetchall()
