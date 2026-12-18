"""Outgoing webhooks: telling customers' systems that their orders moved."""

import datetime
import json


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class WebhookDispatcher:
    """Sends events to the URLs customers registered, and remembers what was delivered."""

    def __init__(self, db, transport, max_attempts=3):
        self.db = db
        self.transport = transport
        self.max_attempts = max_attempts

    def subscribers(self, event):
        return self.db.query(
            "SELECT id, url, secret FROM webhook_subscriptions WHERE event = ? AND active = 1", (event,)
        )

    def send(self, event, payload):
        """Deliver `payload` to every subscriber of `event`; returns how many took it."""
        delivered = 0
        for subscription in self.subscribers(event):
            body = json.dumps({"event": event, "data": payload}, sort_keys=True)
            for attempt in range(1, self.max_attempts + 1):
                status = self.transport.post(subscription["url"], body, subscription["secret"])
                if 200 <= status < 300:
                    self._record_delivery(subscription["id"], event, attempt)
                    delivered += 1
                    break
            else:
                self._log_failure(subscription["id"], event, status)
        return delivered

    def _record_delivery(self, subscription_id, event, attempts):
        self.db.run(
            'INSERT OR IGNORE INTO "audit_log" (actor, action, entity, details, created_at) VALUES (?, ?, ?, ?, ?)',
            ("webhooks", "webhook.delivered", f"subscription:{subscription_id}",
             json.dumps({"event": event, "attempts": attempts}), _now()),
        )

    def _log_failure(self, subscription_id, event, status):
        self.db.run(
            "INSERT INTO webhook_failures (subscription_id, event, status, failed_at) VALUES (?, ?, ?, ?)",
            (subscription_id, event, status, _now()),
        )
