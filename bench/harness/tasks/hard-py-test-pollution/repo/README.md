# ledgerly

Invoices, statements and VAT for a small German seller that also sells abroad.
Pure Python, standard library only.

## Layout

| Module | What it does |
|---|---|
| `ledgerly/currencies.py` | The known currencies: code, symbol, minor units |
| `ledgerly/money.py` | `Money`, an exact amount in minor units of one currency |
| `ledgerly/rounding.py` | Decimal amounts to whole minor units; cash rounding |
| `ledgerly/locales.py` | Number conventions per locale, and the active locale (`use_locale`) |
| `ledgerly/formatting.py` | Money and rates as text in a locale |
| `ledgerly/tax.py` | `TaxTable`: VAT rates by product category; the tax of a line |
| `ledgerly/crossborder.py` | Which tax table applies to a customer abroad (reverse charge, exports) |
| `ledgerly/vat_relief.py` | VAT relief for registered charities |
| `ledgerly/items.py` | `LineItem`: quantity, unit price, category, discount |
| `ledgerly/discounts.py` | Volume discounts and discount arithmetic |
| `ledgerly/invoice.py` | `Invoice`: lines, subtotal, tax breakdown, total, due date |
| `ledgerly/numbering.py` | Invoice numbers per year (`INV-2026-0001`) |
| `ledgerly/customers.py` | `Customer` records |
| `ledgerly/terms.py` | Payment terms: due date, early payment discount |
| `ledgerly/payments.py` | Payments and how they are allocated to open invoices |
| `ledgerly/fx.py` | Currency conversion from a table of rates |
| `ledgerly/statement.py` | Account statements over invoices and payments |
| `ledgerly/render/` | Plain text invoices and statements, CSV export |

## Conventions

- Amounts are `Money` values; arithmetic never mixes currencies.
- Tax is computed per line and rounded half up to the minor unit.
- Text for people (invoices, statements) is formatted in the customer's locale.
  `format_money` uses the locale it is given, or the active locale when it is given none.

## Tests

    python -m unittest
