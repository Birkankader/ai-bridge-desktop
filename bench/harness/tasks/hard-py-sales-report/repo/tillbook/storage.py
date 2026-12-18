"""Reading and writing an export folder.

An export is a folder the tills' nightly upload fills (docs/export-format.md):

- stores.json, catalog.json, promotions.json: JSON arrays of records;
- tax-rates.json (optional): {region: {tax class: percent}}; tax.DEFAULT_RATES without it;
- orders.jsonl, refunds.jsonl: one JSON record per line; blank lines are allowed.

Timestamps are ISO 8601 with the offset of the store that wrote them.
"""

import json
import pathlib
from dataclasses import dataclass

from .catalog import Catalog, Product
from .errors import DataError
from .orders import Order
from .promotions import Promotion, PromotionBook
from .repository import OrderRepository
from .returns import Refund
from .stores import Store, StoreDirectory
from .tax import TaxTable

STORES = "stores.json"
CATALOG = "catalog.json"
PROMOTIONS = "promotions.json"
TAX_RATES = "tax-rates.json"
ORDERS = "orders.jsonl"
REFUNDS = "refunds.jsonl"


@dataclass
class Dataset:
    """Everything an export holds."""

    stores: StoreDirectory
    catalog: Catalog
    promotions: PromotionBook
    taxes: TaxTable
    repository: OrderRepository

    @classmethod
    def empty(cls, stores=(), products=(), promotions=(), taxes=None):
        """A dataset with these stores, products and promotions and no orders yet."""
        directory = StoreDirectory(stores)
        return cls(
            stores=directory,
            catalog=Catalog(products),
            promotions=PromotionBook(promotions),
            taxes=taxes or TaxTable(),
            repository=OrderRepository(directory),
        )


def read_json(path):
    """The JSON value of a file; DataError naming the file when it is missing or not JSON."""
    path = pathlib.Path(path)
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise DataError("file is missing", source=path.name) from None
    except json.JSONDecodeError as error:
        raise DataError(f"not JSON: {error.msg}", source=path.name, line=error.lineno) from None


def read_json_array(path):
    value = read_json(path)
    if not isinstance(value, list):
        raise DataError("expected a JSON array", source=pathlib.Path(path).name)
    return value


def read_jsonl(path):
    """(line number, record) for every non-blank line of a JSON Lines file; a missing file has none."""
    path = pathlib.Path(path)
    if not path.is_file():
        return
    with path.open(encoding="utf-8") as stream:
        for number, text in enumerate(stream, start=1):
            if not text.strip():
                continue
            try:
                record = json.loads(text)
            except json.JSONDecodeError as error:
                raise DataError(f"not JSON: {error.msg}", source=path.name, line=number) from None
            if not isinstance(record, dict):
                raise DataError("expected a JSON object", source=path.name, line=number)
            yield number, record


def load_dataset(folder):
    """The Dataset of an export folder."""
    folder = pathlib.Path(folder)
    if not folder.is_dir():
        raise DataError(f"no export folder at {folder}")
    stores = StoreDirectory(Store.from_dict(item, source=STORES) for item in read_json_array(folder / STORES))
    catalog = Catalog(Product.from_dict(item, source=CATALOG) for item in read_json_array(folder / CATALOG))
    promotions = PromotionBook()
    if (folder / PROMOTIONS).is_file():
        for item in read_json_array(folder / PROMOTIONS):
            promotion = Promotion.from_dict(item, source=PROMOTIONS)
            stores.get(promotion.store)
            promotions.add(promotion)
    taxes = TaxTable(read_json(folder / TAX_RATES)) if (folder / TAX_RATES).is_file() else TaxTable()
    repository = OrderRepository(stores)
    for number, record in read_jsonl(folder / ORDERS):
        repository.add_order(Order.from_dict(record, source=ORDERS, line=number))
    for number, record in read_jsonl(folder / REFUNDS):
        repository.add_refund(Refund.from_dict(record, source=REFUNDS, line=number))
    return Dataset(stores=stores, catalog=catalog, promotions=promotions, taxes=taxes, repository=repository)


def save_dataset(dataset, folder):
    """Write a Dataset as an export folder; timestamps get the offset of their store."""
    folder = pathlib.Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    _write_json(folder / STORES, [store.to_dict() for store in dataset.stores])
    _write_json(folder / CATALOG, [product.to_dict() for product in dataset.catalog])
    _write_json(folder / PROMOTIONS, [promotion.to_dict() for promotion in dataset.promotions])
    _write_json(folder / TAX_RATES, dataset.taxes.to_dict())
    with (folder / ORDERS).open("w", encoding="utf-8", newline="\n") as stream:
        for order in dataset.repository.orders():
            zone = dataset.stores.get(order.store).zone
            stream.write(json.dumps(order.to_dict(zone), ensure_ascii=False) + "\n")
    with (folder / REFUNDS).open("w", encoding="utf-8", newline="\n") as stream:
        for refund in dataset.repository.refunds():
            zone = dataset.stores.get(refund.store).zone
            stream.write(json.dumps(refund.to_dict(zone), ensure_ascii=False) + "\n")


def _write_json(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
