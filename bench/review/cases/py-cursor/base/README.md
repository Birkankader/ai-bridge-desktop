# Orders service

Reads orders from SQLite and hands them to the web layer and to the nightly export.

- `orders/store.py`: the queries
- `orders/api.py`: what the web layer calls
- `orders/export.py`: the nightly CSV
