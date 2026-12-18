"""Sales by hour of the store's clock, for the staffing plan."""

from .. import clock


def sales_by_hour(priced_orders, zone):
    """{local hour: (orders, sales)} for the hours that had orders, hours 0-23 on the clock of
    `zone` (the store's)."""
    hours = {}
    for priced in priced_orders:
        hour = clock.local_hour(priced.order.placed_at, zone)
        count, sales = hours.get(hour, (0, 0))
        hours[hour] = (count + 1, sales + priced.total)
    return dict(sorted(hours.items()))


def busiest_hour(by_hour):
    """The hour with the most orders (the earliest of equals), or None without orders."""
    best = None
    for hour, (count, _) in sorted(by_hour.items()):
        if best is None or count > by_hour[best][0]:
            best = hour
    return best


def hour_label(hour):
    """'07:00-08:00' for hour 7."""
    return f"{hour:02d}:00-{(hour + 1) % 24:02d}:00"
