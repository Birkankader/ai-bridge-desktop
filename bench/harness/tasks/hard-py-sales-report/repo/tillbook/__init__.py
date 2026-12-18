"""tillbook: the sales ledger of a small chain of convenience stores.

It reads the exports the stores' tills upload every night (see docs/export-format.md), works out
what every order cost by the chain's pricing rules, and writes the daily and period sales reports
the stores reconcile their cash drawers against.

The modules, from the bottom up:

- money, currency: integer amounts in minor units and the one rounding rule;
- zones, clock: fixed-offset time zones, instants and business days;
- stores, catalog, tax, promotions, loyalty: the reference data;
- orders, payments, returns: what the tills recorded;
- pricing: what an order costs;
- repository, storage, ledger, validation: an export, loaded, checked and priced;
- reporting: the reports, and cli: the command line.
"""

__version__ = "2.4.1"
