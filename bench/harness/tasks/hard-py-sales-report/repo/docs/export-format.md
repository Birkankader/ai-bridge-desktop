# The till export

A folder with these files. JSON files are UTF-8. Amounts are integers in the minor unit of the
store's currency.

## stores.json

An array of stores:

```json
{"code": "TYO-01", "name": "Tokyo Shibuya", "zone": "Asia/Tokyo", "currency": "JPY",
 "tax_region": "JP", "prices_include_tax": true, "opened": "2026-02-02"}
```

`zone` must be one of the zones in `tillbook/zones.py`. `opened` is optional.

## catalog.json

An array of products: `sku`, `name`, `category` (one of `catalog.CATEGORIES`) and `tax_class`
(`standard`, `reduced` or `exempt`).

## promotions.json

An array of promotions, per store in the order of priority for equal discounts:

```json
{"code": "TYO-BAKERY20", "store": "TYO-01", "kind": "percent", "value": "20",
 "first_day": "2026-03-01", "last_day": "2026-03-03", "categories": ["bakery"]}
{"code": "TYO-TEA3FOR2", "store": "TYO-01", "kind": "multibuy", "buy": 3, "pay": 2,
 "first_day": "2026-03-01", "last_day": "2026-03-07", "skus": ["V002"]}
{"code": "TYO-ONIGIRI30", "store": "TYO-01", "kind": "amount", "value": 30,
 "first_day": "2026-03-04", "last_day": "2026-03-07", "skus": ["R001"]}
```

`first_day` and `last_day` are business days of the store, both included. A percent `value` is a
string, so that 12.5 stays exact.

## tax-rates.json (optional)

`{"JP": {"standard": "10", "reduced": "8", "exempt": "0"}, ...}`, rates in percent as strings.
Without the file the rates of `tax.DEFAULT_RATES` apply.

## orders.jsonl

One order per line:

```json
{"id": "TYO-01-20260304-0007", "store": "TYO-01", "placed_at": "2026-03-04T08:15:27+09:00",
 "status": "completed", "member": "silver",
 "lines": [{"sku": "B002", "qty": 2, "unit_price": 290}],
 "payments": [{"method": "card", "amount": 551}]}
```

- `placed_at`: ISO 8601 with the offset of the store's zone, as the till's clock showed it.
- `status`: `completed` or `voided` (cancelled before payment; no payments).
- `member`: the tier of the member card shown, if any (`silver`, `gold`, `staff`).
- `lines`: SKU, quantity and the unit price the till charged, before any discount.
- `payments`: the tenders (`cash`, `card`, `voucher`, `mobile`), adding up to what was charged.

The id is the store code, the business day and a number the till counts up during the day.

## refunds.jsonl

One refund per line:

```json
{"id": "TYO-01-R-0003", "order": "TYO-01-20260302-0011", "store": "TYO-01",
 "refunded_at": "2026-03-04T08:40:00+09:00", "items": [{"line": 0, "qty": 1}],
 "payout": 123, "method": "cash"}
```

`items[].line` is the 0-based index of the order's line; `payout` is what the till paid back.
