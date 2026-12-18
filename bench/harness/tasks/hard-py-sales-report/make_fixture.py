"""Writes repo/data/ (the sample till export) and expected.json (the hidden checks' answers).

The tills' amounts (payments, refund payouts) and the expected daily reports are worked out here
with an implementation of the README's rules of its own, independent of tillbook, so the
reference solution is checked against it, not against itself.

Run it from anywhere; the output is committed, so the fixture never changes by accident.
"""

import json
import pathlib
import random
from datetime import date, datetime, time, timedelta, timezone
from fractions import Fraction

HERE = pathlib.Path(__file__).resolve().parent
DATA = HERE / "repo" / "data"
rng = random.Random(20261217)

FIRST, LAST = date(2026, 3, 1), date(2026, 3, 7)
REPORT_DAYS = [FIRST - timedelta(days=1) + timedelta(days=i) for i in range(9)]  # 28 Feb .. 8 Mar

STORES = [
    {"code": "BLR-01", "name": "Bengaluru Indiranagar", "zone": "Asia/Kolkata", "currency": "INR",
     "tax_region": "IN-KA", "prices_include_tax": True, "opened": "2025-06-02"},
    {"code": "PHX-01", "name": "Phoenix Camelback", "zone": "America/Phoenix", "currency": "USD",
     "tax_region": "US-AZ-PHX", "prices_include_tax": False, "opened": "2026-02-16"},
    {"code": "RKV-01", "name": "Reykjavik Laugavegur", "zone": "Atlantic/Reykjavik", "currency": "ISK",
     "tax_region": "IS", "prices_include_tax": True, "opened": "2024-11-04"},
    {"code": "TYO-01", "name": "Tokyo Shibuya", "zone": "Asia/Tokyo", "currency": "JPY",
     "tax_region": "JP", "prices_include_tax": True, "opened": "2026-02-02"},
]
OFFSETS = {"Asia/Kolkata": 330, "America/Phoenix": -420, "Atlantic/Reykjavik": 0, "Asia/Tokyo": 540}
HOURS = {"BLR-01": (7, 23), "PHX-01": (6, 23), "RKV-01": (8, 23), "TYO-01": (0, 24)}

RATES = {
    "JP": {"standard": "10", "reduced": "8", "exempt": "0"},
    "US-AZ-PHX": {"standard": "8.6", "reduced": "2", "exempt": "0"},
    "IN-KA": {"standard": "18", "reduced": "5", "exempt": "0"},
    "IS": {"standard": "24", "reduced": "11", "exempt": "0"},
}

PRODUCTS = [
    ("B001", "Croissant", "bakery", "reduced", 245),
    ("B002", "Melon pan", "bakery", "reduced", 195),
    ("B003", "Sourdough loaf", "bakery", "reduced", 549),
    ("B004", "Cinnamon roll", "bakery", "reduced", 325),
    ("V001", "Still water 500 ml", "beverages", "reduced", 125),
    ("V002", "Green tea 500 ml", "beverages", "reduced", 189),
    ("V003", "Cola 350 ml", "beverages", "standard", 175),
    ("V004", "Cold brew coffee", "beverages", "reduced", 395),
    ("V005", "Orange juice 1 l", "beverages", "reduced", 449),
    ("V006", "Energy drink", "beverages", "standard", 299),
    ("D001", "Milk 1 l", "dairy", "reduced", 265),
    ("D002", "Greek yogurt", "dairy", "reduced", 155),
    ("D003", "Cheddar slices", "dairy", "reduced", 479),
    ("D004", "Butter 200 g", "dairy", "reduced", 389),
    ("P001", "Bananas", "produce", "reduced", 199),
    ("P002", "Apples, bag of 4", "produce", "reduced", 429),
    ("P003", "Salad bowl", "produce", "reduced", 579),
    ("P004", "Cut fruit cup", "produce", "reduced", 345),
    ("S001", "Potato chips", "snacks", "reduced", 229),
    ("S002", "Chocolate bar", "snacks", "reduced", 165),
    ("S003", "Rice crackers", "snacks", "reduced", 210),
    ("S004", "Trail mix", "snacks", "reduced", 485),
    ("S005", "Chewing gum", "snacks", "standard", 135),
    ("R001", "Onigiri, salmon", "ready-meals", "reduced", 175),
    ("R002", "Egg sandwich", "ready-meals", "reduced", 395),
    ("R003", "Chicken bento", "ready-meals", "reduced", 650),
    ("R004", "Instant noodles", "ready-meals", "reduced", 145),
    ("H001", "Paper towels", "household", "standard", 599),
    ("H002", "Dish soap", "household", "standard", 349),
    ("H003", "Batteries AA, 4", "household", "standard", 799),
    ("H004", "Trash bags", "household", "standard", 649),
    ("C001", "Toothpaste", "personal-care", "standard", 389),
    ("C002", "Hand cream", "personal-care", "standard", 699),
    ("C003", "Face masks, 7", "personal-care", "standard", 499),
    ("N001", "Daily newspaper", "newspapers", "exempt", 150),
    ("N002", "Magazine", "newspapers", "standard", 899),
]
PRODUCT = {sku: (name, category, tax_class) for sku, name, category, tax_class, _ in PRODUCTS}

PROMOTIONS = [
    {"code": "TYO-BAKERY20", "store": "TYO-01", "kind": "percent", "value": "20",
     "first_day": "2026-03-01", "last_day": "2026-03-03", "categories": ["bakery"]},
    {"code": "TYO-MELONPAN40", "store": "TYO-01", "kind": "amount", "value": 40,
     "first_day": "2026-03-02", "last_day": "2026-03-04", "skus": ["B002"]},
    {"code": "TYO-TEA3FOR2", "store": "TYO-01", "kind": "multibuy", "buy": 3, "pay": 2,
     "first_day": "2026-03-01", "last_day": "2026-03-07", "skus": ["V002"]},
    {"code": "TYO-ONIGIRI30", "store": "TYO-01", "kind": "amount", "value": 30,
     "first_day": "2026-03-04", "last_day": "2026-03-07", "skus": ["R001"]},
    {"code": "PHX-DRINKS15", "store": "PHX-01", "kind": "percent", "value": "15",
     "first_day": "2026-03-02", "last_day": "2026-03-05", "categories": ["beverages"]},
    {"code": "PHX-CHIPS2FOR1", "store": "PHX-01", "kind": "multibuy", "buy": 2, "pay": 1,
     "first_day": "2026-03-01", "last_day": "2026-03-07", "skus": ["S001"]},
    {"code": "PHX-DAIRY50", "store": "PHX-01", "kind": "amount", "value": 50,
     "first_day": "2026-03-05", "last_day": "2026-03-07", "categories": ["dairy"]},
    {"code": "BLR-SNACKS10", "store": "BLR-01", "kind": "percent", "value": "10",
     "first_day": "2026-03-01", "last_day": "2026-03-07", "categories": ["snacks"]},
    {"code": "BLR-NOODLES4FOR3", "store": "BLR-01", "kind": "multibuy", "buy": 4, "pay": 3,
     "first_day": "2026-03-01", "last_day": "2026-03-07", "skus": ["R004"]},
    {"code": "BLR-CARE12.5", "store": "BLR-01", "kind": "percent", "value": "12.5",
     "first_day": "2026-03-03", "last_day": "2026-03-06", "categories": ["personal-care"]},
    {"code": "RKV-COFFEE25", "store": "RKV-01", "kind": "percent", "value": "25",
     "first_day": "2026-03-03", "last_day": "2026-03-06", "skus": ["V004"]},
    {"code": "RKV-BREAD100", "store": "RKV-01", "kind": "amount", "value": 100,
     "first_day": "2026-03-01", "last_day": "2026-03-02", "categories": ["bakery"]},
]
MEMBER_PERCENT = {"silver": 5, "gold": 10, "staff": 15}
STORE = {store["code"]: store for store in STORES}


def store_price(code, base):
    if code == "PHX-01":
        return base
    if code == "TYO-01":
        return max(10, round(base * 1.5 / 10) * 10)
    if code == "RKV-01":
        return max(10, round(base * 1.4 / 10) * 10)
    return max(50, round(base * 0.85 * 2) * 50)


PRICES = {store["code"]: {sku: store_price(store["code"], base) for sku, *_, base in PRODUCTS} for store in STORES}


# The rules, written out again ---------------------------------------------------------------------

def half_up(value):
    """A non-negative Fraction rounded to a whole number, halves up."""
    value = Fraction(value)
    assert value >= 0
    whole, rest = divmod(value.numerator, value.denominator)
    return whole + (1 if 2 * rest >= value.denominator else 0)


def half_even(value):
    return round(Fraction(value))


def local_day(code, instant):
    return (instant + timedelta(minutes=OFFSETS[STORE[code]["zone"]])).date()


def promotion_discount(promotion, unit, qty):
    if promotion["kind"] == "percent":
        return half_up(Fraction(unit * qty) * Fraction(promotion["value"]) / 100)
    if promotion["kind"] == "amount":
        return min(promotion["value"], unit) * qty
    return (qty // promotion["buy"]) * (promotion["buy"] - promotion["pay"]) * unit


def price_line(code, day, sku, qty, unit, tier, rounding=half_up):
    store = STORE[code]
    _, category, tax_class = PRODUCT[sku]
    gross = unit * qty
    best, best_discount = None, 0
    for promotion in PROMOTIONS:
        if promotion["store"] != code:
            continue
        if not promotion["first_day"] <= day.isoformat() <= promotion["last_day"]:
            continue
        if sku not in promotion.get("skus", ()) and category not in promotion.get("categories", ()):
            continue
        discount = promotion_discount(promotion, unit, qty)
        if discount > best_discount:
            best, best_discount = promotion, discount
    member = 0
    if best is None and tier:
        member = rounding(Fraction(gross * MEMBER_PERCENT[tier], 100))
    net = gross - best_discount - member
    rate = Fraction(RATES[store["tax_region"]][tax_class])
    if rate == 0:
        tax = 0
    elif store["prices_include_tax"]:
        tax = half_up(net * rate / (100 + rate))
    else:
        tax = half_up(net * rate / 100)
    total = net if store["prices_include_tax"] else net + tax
    return {"gross": gross, "discount": best_discount + member, "member": member, "tax": tax, "total": total}


def price_order(order, rounding=half_up):
    day = local_day(order["store"], order["at"])
    return [price_line(order["store"], day, line["sku"], line["qty"], line["unit_price"], order.get("member"), rounding)
            for line in order["lines"]]


def refund_line(total, qty, sold, rounding=half_up):
    return rounding(Fraction(total * qty, sold))


# Generating ---------------------------------------------------------------------------------------

def random_time(code, day):
    first, last = HOURS[code]
    seconds = rng.randrange(first * 3600, last * 3600)
    local = datetime.combine(day, time()) + timedelta(seconds=seconds)
    return local - timedelta(minutes=OFFSETS[STORE[code]["zone"]])


def at_local(code, day, hh, mm, ss=0):
    local = datetime.combine(day, time(hh, mm, ss))
    return local - timedelta(minutes=OFFSETS[STORE[code]["zone"]])


def random_lines(code):
    count = rng.choice([1, 1, 2, 2, 2, 3, 3, 4])
    skus = rng.sample([sku for sku, *_ in PRODUCTS], count)
    lines = []
    for sku in skus:
        qty = rng.choice([1, 1, 1, 2, 2, 3])
        if sku in ("V002", "S001", "R004") and rng.random() < 0.5:
            qty = rng.choice([2, 3, 4, 5])
        lines.append({"sku": sku, "qty": qty, "unit_price": PRICES[code][sku]})
    return lines


def random_tier():
    if rng.random() < 0.45:
        return rng.choices(["silver", "gold", "staff"], weights=[55, 30, 15])[0]
    return None


def payments_for(total):
    if total == 0:
        return []
    roll = rng.random()
    if roll < 0.12:
        cash = total // 2
        return [{"method": "cash", "amount": cash}, {"method": "card", "amount": total - cash}]
    if roll < 0.45:
        return [{"method": "cash", "amount": total}]
    if roll < 0.55:
        return [{"method": "mobile", "amount": total}]
    return [{"method": "card", "amount": total}]


def make_orders():
    orders = []
    for store in STORES:
        code = store["code"]
        for offset in range((LAST - FIRST).days + 1):
            day = FIRST + timedelta(days=offset)
            times = [random_time(code, day) for _ in range(rng.randint(16, 23))]
            if code == "TYO-01":
                times += [at_local(code, day, rng.randint(0, 8), rng.randint(0, 59), rng.randint(0, 59)) for _ in range(3)]
                if day == date(2026, 3, 4):
                    times += [at_local(code, day, 0, 0, 0), at_local(code, day, 8, 59, 59)]
                if day == date(2026, 3, 3):
                    times += [at_local(code, day, 23, 59, 59)]
            if code == "PHX-01":
                times += [at_local(code, day, rng.randint(17, 22), rng.randint(0, 59), rng.randint(0, 59)) for _ in range(3)]
                if day == date(2026, 3, 4):
                    times += [at_local(code, day, 16, 59, 59), at_local(code, day, 17, 0, 0)]
            for at in times:
                orders.append({"store": code, "at": at, "lines": random_lines(code), "member": random_tier(),
                               "status": "voided" if rng.random() < 0.04 else "completed"})
    orders.sort(key=lambda order: (order["store"], order["at"]))
    counters = {}
    for order in orders:
        day = local_day(order["store"], order["at"])
        key = (order["store"], day)
        counters[key] = counters.get(key, 0) + 1
        order["id"] = f"{order['store']}-{day.strftime('%Y%m%d')}-{counters[key]:04d}"
        if order["status"] == "completed":
            order["priced"] = price_order(order)
            order["payments"] = payments_for(sum(line["total"] for line in order["priced"]))
        else:
            order["payments"] = []
    return orders


def make_refunds(orders):
    """1-3 random refunds per store and day, plus refunds of halves that round differently
    half-up and half-even, some of them in the hours where the UTC date and the store's differ."""
    refunds = []
    by_store = {}
    for order in orders:
        if order["status"] == "completed":
            by_store.setdefault(order["store"], []).append(order)
    for store in STORES:
        code = store["code"]
        done = by_store[code]
        for offset in range((LAST - FIRST).days + 1):
            day = FIRST + timedelta(days=offset)
            wanted = [random_time(code, day) for _ in range(rng.randint(1, 3))]
            if code == "TYO-01":
                wanted.append(at_local(code, day, rng.randint(5, 8), rng.randint(0, 59)))
            if code == "PHX-01":
                wanted.append(at_local(code, day, rng.randint(17, 22), rng.randint(0, 59)))
            for index, at in enumerate(sorted(wanted)):
                earlier = [o for o in done if at - timedelta(days=3) <= o["at"] < at - timedelta(minutes=10)]
                if not earlier:
                    continue
                halves = [(o, i) for o in earlier for i, line in enumerate(o["lines"])
                          if line["qty"] == 2 and o["priced"][i]["total"] % 4 == 1]
                if index == 0 and halves:
                    order, line = rng.choice(halves)
                    qty = 1
                else:
                    order = rng.choice(earlier)
                    line = rng.randrange(len(order["lines"]))
                    qty = rng.randint(1, order["lines"][line]["qty"])
                refunds.append({"store": code, "at": at, "order": order, "line": line, "qty": qty})
    refunds.sort(key=lambda refund: (refund["store"], refund["at"]))
    taken = {}
    kept = []
    for refund in refunds:
        key = (refund["order"]["id"], refund["line"])
        sold = refund["order"]["lines"][refund["line"]]["qty"]
        if taken.get(key, 0) + refund["qty"] > sold:
            continue
        taken[key] = taken.get(key, 0) + refund["qty"]
        kept.append(refund)
    counters = {}
    for refund in kept:
        counters[refund["store"]] = counters.get(refund["store"], 0) + 1
        refund["id"] = f"{refund['store']}-R-{counters[refund['store']]:04d}"
        line_total = refund["order"]["priced"][refund["line"]]["total"]
        sold = refund["order"]["lines"][refund["line"]]["qty"]
        refund["payout"] = refund_line(line_total, refund["qty"], sold)
        methods = {payment["method"] for payment in refund["order"]["payments"]}
        refund["method"] = "cash" if "cash" in methods or not methods else sorted(methods)[0]
    return kept


# Writing ------------------------------------------------------------------------------------------

def stamp(code, instant):
    minutes = OFFSETS[STORE[code]["zone"]]
    zone = timezone(timedelta(minutes=minutes))
    return instant.replace(tzinfo=timezone.utc).astimezone(zone).isoformat(timespec="seconds")


def write(orders, refunds):
    DATA.mkdir(parents=True, exist_ok=True)

    def dump(name, value):
        (DATA / name).write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")

    dump("stores.json", STORES)
    dump("catalog.json", [{"sku": sku, "name": name, "category": category, "tax_class": tax_class}
                          for sku, name, category, tax_class, _ in PRODUCTS])
    dump("promotions.json", PROMOTIONS)
    dump("tax-rates.json", RATES)
    with (DATA / "orders.jsonl").open("w", encoding="utf-8", newline="\n") as stream:
        for order in orders:
            record = {"id": order["id"], "store": order["store"], "placed_at": stamp(order["store"], order["at"]),
                      "status": order["status"]}
            if order["member"]:
                record["member"] = order["member"]
            record["lines"] = order["lines"]
            record["payments"] = order["payments"]
            stream.write(json.dumps(record) + "\n")
    with (DATA / "refunds.jsonl").open("w", encoding="utf-8", newline="\n") as stream:
        for refund in refunds:
            stream.write(json.dumps({
                "id": refund["id"], "order": refund["order"]["id"], "store": refund["store"],
                "refunded_at": stamp(refund["store"], refund["at"]),
                "items": [{"line": refund["line"], "qty": refund["qty"]}],
                "payout": refund["payout"], "method": refund["method"],
            }) + "\n")


def expected_reports(orders, refunds):
    out = {}
    for store in STORES:
        code = store["code"]
        days = {}
        for day in REPORT_DAYS:
            done = [o for o in orders if o["store"] == code and o["status"] == "completed" and local_day(code, o["at"]) == day]
            back = [r for r in refunds if r["store"] == code and local_day(code, r["at"]) == day]
            sales = sum(line["total"] for o in done for line in o["priced"])
            refunded = sum(r["payout"] for r in back)
            collected = sum(p["amount"] for o in done for p in o["payments"]) - refunded
            days[day.isoformat()] = {
                "orders": len(done),
                "items": sum(line["qty"] for o in done for line in o["lines"]),
                "gross": sum(line["gross"] for o in done for line in o["priced"]),
                "discounts": sum(line["discount"] for o in done for line in o["priced"]),
                "tax": sum(line["tax"] for o in done for line in o["priced"]),
                "sales": sales,
                "refund_count": len(back),
                "refunds": refunded,
                "net_sales": sales - refunded,
                "collected": collected,
                "over_short": collected - (sales - refunded),
            }
        out[code] = days
    return out


def stats(orders, refunds):
    """How often the two causes show, so the hidden checks are sure to see both."""
    member_halves = 0
    for order in orders:
        if order["status"] != "completed":
            continue
        if price_order(order, half_even) != order["priced"]:
            member_halves += 1
    refund_halves = sum(1 for r in refunds if refund_line(r["order"]["priced"][r["line"]]["total"], r["qty"],
                                                          r["order"]["lines"][r["line"]]["qty"], half_even) != r["payout"])
    shifted = sum(1 for o in orders if (o["store"], local_day(o["store"], o["at"])) != (o["store"], o["at"].date()))
    shifted_refunds = sum(1 for r in refunds if local_day(r["store"], r["at"]) != r["at"].date())
    print(f"{len(orders)} orders, {len(refunds)} refunds; {member_halves} orders priced differently half-even, "
          f"{refund_halves} refunds; {shifted} orders and {shifted_refunds} refunds on another UTC date")


def main():
    orders = make_orders()
    refunds = make_refunds(orders)
    write(orders, refunds)
    (HERE / "expected.json").write_text(json.dumps(expected_reports(orders, refunds), indent=1) + "\n",
                                        encoding="utf-8", newline="\n")
    stats(orders, refunds)


if __name__ == "__main__":
    main()
