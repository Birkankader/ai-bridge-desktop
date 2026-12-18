"""Shipments: what left the building, with which carrier, and what became of it."""

import datetime
import json


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class Repository:
    """The base of the repositories that work on one connection."""

    def __init__(self, conn):
        self.conn = conn

    def _write(self, sql, params=()):
        return self.conn.execute(sql, params).rowcount

    def _read(self, sql, params=()):
        return self.conn.execute(sql, params).fetchall()


class ShipmentRepository(Repository):
    def create(self, audit, actor, order_id, carrier, tracking):
        self._write(
            "INSERT INTO shipments (order_id, carrier, tracking, status, shipped_at) VALUES (?, ?, ?, 'shipped', ?)",
            (order_id, carrier, tracking, _now()),
        )
        shipment_id = self.conn.execute("SELECT last_insert_rowid()").fetchone()[0]
        audit.record(actor, "shipment.created", f"shipment:{shipment_id}", {"order": order_id, "carrier": carrier})
        return shipment_id

    def mark_delivered(self, audit, actor, shipment_id):
        if self._write("UPDATE shipments SET status = 'delivered' WHERE id = ? AND status = 'shipped'", (shipment_id,)):
            audit.record(actor, "shipment.delivered", f"shipment:{shipment_id}")

    def mark_lost(self, actor, shipment_id, note):
        """The carrier lost the parcel: mark it and keep the carrier's note."""
        self._write("UPDATE shipments SET status = 'lost' WHERE id = ?", (shipment_id,))
        self._write(
            "INSERT INTO audit_log (actor, action, entity, details, created_at) VALUES (?, ?, ?, ?, ?)",
            (str(actor), "shipment.lost", f"shipment:{shipment_id}", json.dumps({"note": note}), _now()),
        )

    def open_for_carrier(self, carrier):
        return self._read(
            "SELECT * FROM shipments WHERE carrier = ? AND status = 'shipped' ORDER BY shipped_at", (carrier,)
        )


class ReturnShipmentRepository(Repository):
    def register(self, audit, actor, return_id, carrier, tracking):
        self._write(
            "INSERT INTO return_shipments (return_id, carrier, tracking, registered_at) VALUES (?, ?, ?, ?)",
            (return_id, carrier, tracking, _now()),
        )
        audit.record(actor, "return_shipment.registered", f"return:{return_id}", {"tracking": tracking})
