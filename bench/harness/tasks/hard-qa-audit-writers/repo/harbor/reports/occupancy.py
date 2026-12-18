"""Occupancy: how full each zone and location is."""


def pallets_per_zone(db):
    rows = db.query(
        "SELECT z.code, z.capacity_pallets, COUNT(p.id) AS pallets FROM zones z "
        "LEFT JOIN locations l ON l.aisle LIKE z.code || '%' "
        "LEFT JOIN pallets p ON p.location = l.aisle || '-' || l.bay || '-' || l.level AND p.active = 1 "
        "WHERE z.active = 1 GROUP BY z.code ORDER BY z.code"
    )
    return [
        {"zone": row["code"], "pallets": row["pallets"], "capacity": row["capacity_pallets"],
         "share": row["pallets"] / row["capacity_pallets"] if row["capacity_pallets"] else None}
        for row in rows
    ]


def empty_locations(db, kind=None):
    sql = "SELECT * FROM locations l WHERE l.active = 1 AND NOT EXISTS (SELECT 1 FROM pallets p WHERE p.location = l.aisle || '-' || l.bay || '-' || l.level AND p.active = 1)"
    params = ()
    if kind is not None:
        sql += " AND l.kind = ?"
        params = (kind,)
    return db.query(sql + " ORDER BY l.aisle, l.bay, l.level", params)
