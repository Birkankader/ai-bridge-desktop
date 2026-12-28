"""The nightly CSV of every order of the customers who asked for one."""

import csv

from orders import store


def export_orders(connection, customer_ids, out):
    writer = csv.writer(out)
    writer.writerow(["order", "customer", "total"])
    for customer_id in customer_ids:
        page = 1
        while True:
            rows = store.list_orders(connection, customer_id, page=page, page_size=500)
            if not rows:
                break
            for row in rows:
                writer.writerow([row["id"], row["customer_id"], row["total_cents"] / 100])
            page += 1
