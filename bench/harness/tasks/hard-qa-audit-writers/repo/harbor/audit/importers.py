"""Bringing audit entries from other systems into the audit trail."""

import csv
import io
import json
import sqlite3

from .writer import AuditWriter


class CsvAuditImporter(AuditWriter):
    """Imports the CSV export of the old warehouse system.

    Columns: actor, action, entity, details, created_at. Entries keep the time they had in the
    old system, so they cannot go through `record`, which stamps the current time.
    """

    def parse_rows(self, text):
        rows = []
        for record in csv.DictReader(io.StringIO(text)):
            rows.append((
                record["actor"].strip() or "legacy",
                record["action"].strip(),
                record["entity"].strip(),
                record.get("details") or "{}",
                record["created_at"].strip(),
            ))
        return rows

    def load(self, text, batch_size=500):
        """Import every row of `text`; returns how many were imported."""
        rows = self.parse_rows(text)
        for start in range(0, len(rows), batch_size):
            self._conn.executemany(self.INSERT_SQL, rows[start:start + batch_size])
        return len(rows)


class JsonAuditImporter(AuditWriter):
    """Imports the JSON lines of the carrier portal: one object per line."""

    def load(self, text):
        entries = []
        for line in text.splitlines():
            if not line.strip():
                continue
            item = json.loads(line)
            entries.append((item.get("actor", "carrier-portal"), item["action"], item["entity"], item.get("details")))
        return self.record_many(entries)


class QuietAuditWriter(AuditWriter):
    """An AuditWriter for jobs that may record the same entry twice: a duplicate is skipped."""

    def _insert(self, row):
        try:
            return super()._insert(row)
        except sqlite3.IntegrityError:
            return None
