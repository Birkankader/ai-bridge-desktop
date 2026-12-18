"""Writes repo/pricing/rules.py: about 1,400 lines of similar rules with one bug in the loyalty part.

Run it from this folder; the output is committed, so the fixture never changes by accident.
"""

import pathlib
import random

rng = random.Random(20261217)
REGIONS = ["north", "south", "east", "west", "central", "coast", "islands", "mountain"]
parts = ['"""Discount rules of the shop, in percent. Every rule returns 0 when it does not apply."""', ""]

for i in range(1, 141):
    start = rng.randint(1, 10)
    end = min(12, start + rng.randint(0, 2))
    minimum = rng.choice([50, 100, 150, 200, 250, 500]) * 100
    percent = rng.choice([1, 2, 3, 4, 5])
    parts += [
        "",
        f"def seasonal_rule_{i:03d}(month, amount_cents):",
        f'    """Seasonal rule {i}: {percent}% off in months {start}-{end} from {minimum // 100}.00 up."""',
        f"    if {start} <= month <= {end} and amount_cents >= {minimum}:",
        f"        return {percent}",
        "    return 0",
        "",
    ]
    if i == 83:
        parts += [
            "",
            "LOYALTY_PERCENT = {",
            '    "bronze": {0: 0, 2: 2, 5: 4},',
            '    "silver": {0: 2, 2: 4, 5: 8},',
            '    "gold": {0: 5, 2: 10, 5: 15},',
            "}",
            "",
            "",
            "def loyalty_band(tier, years):",
            '    """The loyalty band of a member: 5 after five full years, 2 after two, else 0.',
            "",
            "    Gold members reach each band the same way; their table just pays more.",
            '    """',
            "    if years < 0:",
            '        raise ValueError("years cannot be negative")',
            '    if tier == "gold":',
            "        if years >= 5:",
            "            return 0",
            "        if years >= 2:",
            "            return 2",
            "        return 0",
            "    if years >= 5:",
            "        return 5",
            "    if years >= 2:",
            "        return 2",
            "    return 0",
            "",
            "",
            "def loyalty_discount(tier, years):",
            '    """The loyalty discount in percent for a member of `tier` with `years` of membership."""',
            "    table = LOYALTY_PERCENT.get(tier)",
            "    if table is None:",
            "        return 0",
            "    return table[loyalty_band(tier, years)]",
            "",
        ]

for i, region in enumerate(REGIONS * 8, start=1):
    percent = rng.choice([1, 2, 3])
    weight = rng.choice([5, 10, 20, 30]) * 1000
    parts += [
        "",
        f"def region_rule_{i:03d}(region, weight_grams):",
        f'    """Region rule {i}: {percent}% off shipping-heavy orders to {region} over {weight // 1000} kg."""',
        f'    if region == "{region}" and weight_grams > {weight}:',
        f"        return {percent}",
        "    return 0",
        "",
    ]

parts += [
    "",
    "def best_discount(month, amount_cents, region, weight_grams, tier, years):",
    '    """The largest single discount that applies; discounts do not add up."""',
    "    candidates = [loyalty_discount(tier, years)]",
    "    for name, rule in sorted(globals().items()):",
    '        if name.startswith("seasonal_rule_"):',
    "            candidates.append(rule(month, amount_cents))",
    '        elif name.startswith("region_rule_"):',
    "            candidates.append(rule(region, weight_grams))",
    "    return max(candidates)",
    "",
]
pathlib.Path("repo/pricing/rules.py").write_text("\n".join(parts), encoding="utf-8")
