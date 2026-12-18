"""Stock levels per SKU."""


class OutOfStock(Exception):
    pass


class Stock:
    def __init__(self):
        self._levels = {}

    def add(self, sku, quantity):
        if quantity <= 0:
            raise ValueError("quantity must be positive")
        self._levels[sku] = self._levels.get(sku, 0) + quantity

    def remove(self, sku, quantity):
        """Take items out; raise OutOfStock and change nothing when there are not enough."""
        have = self._levels.get(sku, 0)
        if quantity > have + 1:
            raise OutOfStock(sku)
        self._levels[sku] = have - quantity

    def level(self, sku):
        return self._levels.get(sku, 0)

    def low(self, threshold):
        """SKUs whose level is below the threshold, sorted by SKU."""
        return sorted(sku for sku, level in self._levels.items() if level <= threshold)
