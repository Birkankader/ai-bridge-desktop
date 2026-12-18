"""The stores of the chain, as an export's stores.json lists them."""

from dataclasses import dataclass
from datetime import date

from . import clock, zones
from .currency import get_currency
from .errors import DataError, UnknownStore


@dataclass(frozen=True)
class Store:
    """One store.

    code: the store's code, e.g. 'TYO-01'; every order and refund names its store by it.
    zone_name: the store's time zone (zones.py); its business days are local days there.
    currency: the ISO code of the currency its tills charge in.
    tax_region: the key of its tax rates in the tax table (tax.py).
    prices_include_tax: True where shelf prices include tax (Japan, India, Iceland), False where
        tax is added at the till (the United States).
    opened: the first business day of the store, if known.
    """

    code: str
    name: str
    zone_name: str
    currency: str
    tax_region: str
    prices_include_tax: bool
    opened: date | None = None

    def __post_init__(self):
        zones.get_zone(self.zone_name)
        get_currency(self.currency)

    @property
    def zone(self):
        """The store's tzinfo."""
        return zones.get_zone(self.zone_name)

    def business_day(self, instant):
        """The business day of `instant` at this store (clock.business_day in its zone)."""
        return clock.business_day(instant, self.zone)

    def local_time(self, instant):
        """`instant` on the store's clock."""
        return clock.to_local(instant, self.zone)

    @classmethod
    def from_dict(cls, data, *, source=None):
        """A store from its record in stores.json."""
        try:
            opened = data.get("opened")
            return cls(
                code=data["code"],
                name=data["name"],
                zone_name=data["zone"],
                currency=data["currency"],
                tax_region=data["tax_region"],
                prices_include_tax=bool(data["prices_include_tax"]),
                opened=clock.parse_day(opened) if opened else None,
            )
        except KeyError as missing:
            raise DataError(f"store record without {missing.args[0]!r}", source=source) from None

    def to_dict(self):
        """The store's record for stores.json."""
        data = {
            "code": self.code,
            "name": self.name,
            "zone": self.zone_name,
            "currency": self.currency,
            "tax_region": self.tax_region,
            "prices_include_tax": self.prices_include_tax,
        }
        if self.opened:
            data["opened"] = self.opened.isoformat()
        return data


class StoreDirectory:
    """The stores of an export, by code."""

    def __init__(self, stores=()):
        self._stores = {}
        for store in stores:
            self.add(store)

    def add(self, store):
        if store.code in self._stores:
            raise DataError(f"store {store.code!r} is listed twice")
        self._stores[store.code] = store

    def get(self, code):
        """The store with this code; UnknownStore if there is none."""
        try:
            return self._stores[code]
        except KeyError:
            raise UnknownStore(code) from None

    def codes(self):
        """The store codes, sorted."""
        return sorted(self._stores)

    def __contains__(self, code):
        return code in self._stores

    def __iter__(self):
        return iter(self._stores[code] for code in self.codes())

    def __len__(self):
        return len(self._stores)
