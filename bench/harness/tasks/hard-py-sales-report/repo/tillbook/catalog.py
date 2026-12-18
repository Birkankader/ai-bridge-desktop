"""The products the stores sell, as an export's catalog.json lists them.

Prices are not in the catalog: every store sets its own, and each order line carries the unit
price the till charged. The catalog says what a product is: its name, its category (for the
category breakdown and for promotions) and its tax class (for the tax rate).
"""

from dataclasses import dataclass

from .errors import DataError, UnknownProduct

CATEGORIES = (
    "bakery",
    "beverages",
    "dairy",
    "produce",
    "snacks",
    "ready-meals",
    "household",
    "personal-care",
    "newspapers",
)

TAX_CLASSES = ("standard", "reduced", "exempt")


@dataclass(frozen=True)
class Product:
    """A product: SKU, name, category (one of CATEGORIES) and tax class (one of TAX_CLASSES)."""

    sku: str
    name: str
    category: str
    tax_class: str

    def __post_init__(self):
        if self.category not in CATEGORIES:
            raise DataError(f"product {self.sku}: unknown category {self.category!r}")
        if self.tax_class not in TAX_CLASSES:
            raise DataError(f"product {self.sku}: unknown tax class {self.tax_class!r}")

    @classmethod
    def from_dict(cls, data, *, source=None):
        try:
            return cls(
                sku=data["sku"],
                name=data["name"],
                category=data["category"],
                tax_class=data["tax_class"],
            )
        except KeyError as missing:
            raise DataError(f"product record without {missing.args[0]!r}", source=source) from None

    def to_dict(self):
        return {"sku": self.sku, "name": self.name, "category": self.category, "tax_class": self.tax_class}


class Catalog:
    """Products by SKU."""

    def __init__(self, products=()):
        self._products = {}
        for product in products:
            self.add(product)

    def add(self, product):
        if product.sku in self._products:
            raise DataError(f"product {product.sku!r} is listed twice")
        self._products[product.sku] = product

    def get(self, sku):
        """The product with this SKU; UnknownProduct if there is none."""
        try:
            return self._products[sku]
        except KeyError:
            raise UnknownProduct(sku) from None

    def skus(self):
        return sorted(self._products)

    def in_category(self, category):
        """The products of a category, by SKU."""
        return [self._products[sku] for sku in self.skus() if self._products[sku].category == category]

    def __contains__(self, sku):
        return sku in self._products

    def __iter__(self):
        return iter(self._products[sku] for sku in self.skus())

    def __len__(self):
        return len(self._products)
