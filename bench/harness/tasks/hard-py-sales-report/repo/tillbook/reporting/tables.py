"""Reports as plain text tables, as the command line prints them.

Amounts are written with currency.format_amount: the currency's decimals, commas between
thousands, the currency's code once in the header.
"""

from .. import zones
from ..currency import format_amount
from . import categories, hourly

LABEL_WIDTH = 18
VALUE_WIDTH = 14


def _row(label, value):
    return f"{label:<{LABEL_WIDTH}}{value:>{VALUE_WIDTH}}"


def render_daily(report, *, hours=False, by_category=False):
    """The text of a DailyReport, optionally with its hours and categories."""
    money = lambda amount, signed=False: format_amount(amount, report.currency, signed=signed)  # noqa: E731
    lines = [
        "Daily sales report",
        f"Store     {report.store}  {report.store_name}",
        f"Day       {report.day.isoformat()} ({report.zone_name}, UTC{zones.offset_label(report.zone_name)})",
        f"Currency  {report.currency}",
        "",
        _row("Orders", str(report.orders)),
        _row("Items sold", str(report.items)),
        _row("Gross", money(report.gross)),
        _row("Discounts", money(-report.discounts)),
        _row("Tax (included)" if report.prices_include_tax else "Tax", money(report.tax)),
        _row("Sales", money(report.sales)),
        _row(f"Refunds ({report.refund_count})", money(-report.refunds)),
        _row("Net sales", money(report.net_sales)),
        _row("Collected", money(report.collected)),
        _row("Over/short", money(report.over_short, signed=True)),
        _row("Average order", money(report.average_order)),
    ]
    if hours:
        lines += ["", "By hour (store time)"]
        busiest = hourly.busiest_hour(report.by_hour)
        for hour, (count, sales) in report.by_hour.items():
            mark = "  <- busiest" if hour == busiest else ""
            lines.append(f"  {hourly.hour_label(hour)}  {count:>4}  {money(sales):>{VALUE_WIDTH}}{mark}")
    if by_category:
        lines += ["", "By category"]
        for category, (units, sales) in report.by_category.items():
            lines.append(
                f"  {category:<15}{units:>5}  {money(sales):>{VALUE_WIDTH}}  {categories.share(sales, report.sales):>6}"
            )
    return "\n".join(lines) + "\n"


def render_period(report):
    """The text of a PeriodReport: one row per day and a total row."""
    money = lambda amount, signed=False: format_amount(amount, report.currency, signed=signed)  # noqa: E731
    header = f"{'Day':<12}{'Orders':>7}{'Sales':>14}{'Refunds':>12}{'Net sales':>14}{'Over/short':>12}"
    lines = [
        "Period sales report",
        f"Store     {report.store}  {report.store_name}",
        f"Days      {report.first_day.isoformat()} to {report.last_day.isoformat()}",
        f"Currency  {report.currency}",
        "",
        header,
        "-" * len(header),
    ]
    for day in report.days:
        lines.append(
            f"{day.day.isoformat():<12}{day.orders:>7}{money(day.sales):>14}{money(-day.refunds):>12}"
            f"{money(day.net_sales):>14}{money(day.over_short, signed=True):>12}"
        )
    lines.append("-" * len(header))
    lines.append(
        f"{'Total':<12}{report.orders:>7}{money(report.sales):>14}{money(-report.refunds):>12}"
        f"{money(report.net_sales):>14}{money(report.over_short, signed=True):>12}"
    )
    return "\n".join(lines) + "\n"


def render_order(priced):
    """A priced order line by line, as a receipt would show it."""
    currency = priced.store.currency
    money = lambda amount: format_amount(amount, currency)  # noqa: E731
    order = priced.order
    lines = [
        f"Order     {order.order_id} ({order.status})",
        f"Store     {priced.store.code}, business day {priced.business_day.isoformat()}",
        f"Placed    {priced.store.local_time(order.placed_at).isoformat(timespec='seconds')}",
        f"Member    {order.member_tier or 'none'}",
        "",
    ]
    for line in priced.lines:
        lines.append(f"  {line.quantity:>3} x {line.sku:<6} @ {money(line.unit_price):>10}  {money(line.gross):>12}")
        if line.promotion:
            lines.append(f"        {line.promotion:<28}{money(-line.promotion_discount):>12}")
        if line.member_discount:
            lines.append(f"        {'member discount':<28}{money(-line.member_discount):>12}")
    lines += [
        "",
        _row("Gross", money(priced.gross)),
        _row("Discounts", money(-priced.discount)),
        _row("Tax (included)" if priced.store.prices_include_tax else "Tax", money(priced.tax)),
        _row("Total", money(priced.total)),
        _row("Paid", money(order.paid)),
    ]
    return "\n".join(lines) + "\n"


def render_stores(stores):
    """One line per store: code, zone with its offset, currency, name."""
    lines = []
    for store in stores:
        zone = f"{store.zone_name} (UTC{zones.offset_label(store.zone_name)})"
        lines.append(f"{store.code:<8}{zone:<30}{store.currency:<5}{store.name}")
    return "\n".join(lines) + "\n"
