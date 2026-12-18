"""Sales to customers in other countries: which VAT the seller charges.

The seller is in Germany. Customers at home and private customers elsewhere in the EU
pay German VAT. Businesses elsewhere in the EU get services without VAT and account for
it themselves (reverse charge). Customers outside the EU pay no VAT at all (exports).
"""

from decimal import Decimal

from .tax import TaxTable, ZeroRatedTable

HOME_COUNTRY = "DE"

EU_COUNTRIES = frozenset({
    "AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU",
    "IE", "IT", "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK",
})

REVERSE_CHARGE_NOTE = "Reverse charge: VAT to be accounted for by the recipient."
EXPORT_NOTE = "Export outside the EU: no VAT charged."


def is_export(customer, home_country=HOME_COUNTRY):
    return customer.country != home_country and customer.country not in EU_COUNTRIES


def is_reverse_charge(customer, home_country=HOME_COUNTRY):
    """A business customer in another EU country."""
    return (
        customer.country != home_country
        and customer.country in EU_COUNTRIES
        and customer.is_business
    )


def tax_table_for(customer, home_country=HOME_COUNTRY):
    """The tax table for invoices to `customer`."""
    if is_export(customer, home_country):
        return ZeroRatedTable()
    table = TaxTable()
    if is_reverse_charge(customer, home_country):
        table.override("services", Decimal("0"))
    return table


def invoice_note(customer, home_country=HOME_COUNTRY):
    """The line an invoice to `customer` must carry about VAT, or "" when none is needed."""
    if is_export(customer, home_country):
        return EXPORT_NOTE
    if is_reverse_charge(customer, home_country):
        return REVERSE_CHARGE_NOTE
    return ""
