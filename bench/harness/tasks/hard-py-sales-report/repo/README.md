# tillbook

The sales ledger of our convenience stores. Every night each store's tills upload an export of
the day's orders and refunds; tillbook reads it, prices every order by the chain's rules and
prints the reports the store managers reconcile their drawers against.

Python 3.10 or newer, standard library only.

## Running it

    python -m tillbook daily data --store PHX-01 --date 2026-03-04
    python -m tillbook daily data --store TYO-01 --date 2026-03-04 --hours --categories
    python -m tillbook period data --store BLR-01 --from 2026-03-01 --to 2026-03-07 --csv march.csv
    python -m tillbook summary data --date 2026-03-04
    python -m tillbook cashup data --store RKV-01 --date 2026-03-04 --float 20000 cash=48,210 card=95,330
    python -m tillbook order data PHX-01-20260304-0007
    python -m tillbook audit data --store TYO-01
    python -m tillbook stores data
    python -m tillbook check data

`data/` is a sample export: the first week of March 2026 of four stores (Tokyo, Phoenix,
Bengaluru and Reykjavik). Its format is described in [docs/export-format.md](docs/export-format.md).

A daily report looks like this (a store whose prices include tax):

    Daily sales report
    Store     SIN-01  Singapore Tanjong Pagar
    Day       2026-03-04 (Asia/Singapore, UTC+08:00)
    Currency  SGD

    Orders                        31
    Items sold                    97
    Gross                     612.40
    Discounts                 -18.75
    Tax (included)             49.02
    Sales                     593.65
    Refunds (1)                -4.20
    Net sales                 589.45
    Collected                 589.45
    Over/short                  0.00
    Average order              19.15

## The rules

These are the rules the tills apply. tillbook must come to exactly the same amounts, or the
reports do not match the receipts and the drawers.

### Business days

An order belongs to the business day of the store that took it: the calendar date on the store's
own clock at the moment it was placed. A business day runs from 00:00 (included) to 24:00
(excluded) local time. So the Tokyo store's 4 March runs from 3 March 15:00 UTC to 4 March
15:00 UTC, and the Phoenix store's from 4 March 07:00 UTC to 5 March 07:00 UTC.

A refund counts on the business day on which the store made it, not on the day of the order it
refunds. Promotions run on business days too.

### Time zones

A store's time zone is one of the fixed-offset zones in `tillbook/zones.py`. Every store of the
chain is in a zone without daylight saving time; a store in a zone with daylight saving would
need real time zone rules first.

### Money and rounding

Amounts are integers in the currency's minor unit (cents, paise; whole yen and kronur). Every
amount derived from another one -- a percentage discount, a member discount, the tax of a line,
the refunded share of a line -- is computed exactly and then rounded **half-up** (halves away
from zero) to a whole minor unit, line by line. Sums are never rounded again.

### Pricing an order

For every line of an order:

1. gross = unit price x quantity;
2. discount = the best promotion the store runs that business day for the product, or, if none
   applies, the member discount of the customer's tier, or nothing;
3. net = gross - discount;
4. tax = the tax of net at the rate of the store's tax region and the product's tax class;
5. total = net + tax where tax is added at the till (Phoenix), net where prices include tax
   (Tokyo, Bengaluru, Reykjavik; the tax is then the part of net that is tax).

The order's amounts are the sums of its lines'. Details: `pricing.py`, `promotions.py`,
`loyalty.py`, `tax.py`.

### Member discounts

| Tier | Rate |
|---|---|
| silver | 5% |
| gold | 10% |
| staff | 15% |

The rate of the line's gross amount, on every line that has no promotion. Member discounts never
stack with promotions.

### Refunds

A refund gives back, for each returned line, line total x returned units / units sold, rounded
half-up, line by line.

## Reports

| Figure | Meaning |
|---|---|
| Orders, Items sold | the completed orders of the business day (voided ones left out), and their units |
| Gross, Discounts, Tax, Sales | sums over those orders; Sales is what the customers were charged |
| Refunds | the refunds the store made that business day, and what they gave back |
| Net sales | Sales - Refunds |
| Collected | what those orders were paid, less what those refunds paid out |
| Over/short | Collected - Net sales |

Over/short is zero when the tills charged and refunded exactly what the rules say; anything else
is money missing from the drawers, or money that should not be there, and the store manager has
to explain it.

## Development

    python -m unittest

The tests use the sample export in `data/` and small datasets built in the tests
(`tests/helpers.py`).
