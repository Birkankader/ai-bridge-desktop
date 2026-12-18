"""Shipping labels: printed once, reprinted when a label is torn or unreadable."""

import datetime
import json


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def build_audit_insert(table="audit_log"):
    """The statement that records a label event, with the five usual columns as parameters."""
    return f"INSERT INTO {table} (actor, action, entity, details, created_at) VALUES (?, ?, ?, ?, ?)"


class LabelPrinter:
    def __init__(self, conn, printer, audit):
        self.conn = conn
        self.printer = printer
        self.audit = audit

    def print_label(self, shipment_id, actor, zpl):
        cursor = self.conn.execute(
            "INSERT INTO labels (shipment_id, zpl, reprints, printed_at) VALUES (?, ?, 0, ?)",
            (shipment_id, zpl, _now()),
        )
        self.printer.send(zpl)
        self.audit.record(actor, "label.printed", f"label:{cursor.lastrowid}", {"shipment": shipment_id})
        return cursor.lastrowid

    def reprint(self, label_id, actor):
        """Print a label again; how often a label is reprinted tells us which printers are failing."""
        label = self.conn.execute("SELECT zpl, reprints FROM labels WHERE id = ?", (label_id,)).fetchone()
        if label is None:
            raise KeyError(label_id)
        self.printer.send(label[0])
        self.conn.execute("UPDATE labels SET reprints = reprints + 1 WHERE id = ?", (label_id,))
        self.conn.execute(
            build_audit_insert(),
            (str(actor), "label.reprinted", f"label:{label_id}", json.dumps({"count": label[1] + 1}), _now()),
        )

    def void(self, label_id, actor):
        self.conn.execute("UPDATE labels SET voided_at = ? WHERE id = ?", (_now(), label_id))
        self.audit.record(actor, "label.voided", f"label:{label_id}")
