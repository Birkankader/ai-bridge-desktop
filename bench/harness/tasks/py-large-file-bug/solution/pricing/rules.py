"""Discount rules of the shop, in percent. Every rule returns 0 when it does not apply."""


def seasonal_rule_001(month, amount_cents):
    """Seasonal rule 1: 4% off in months 2-4 from 150.00 up."""
    if 2 <= month <= 4 and amount_cents >= 15000:
        return 4
    return 0


def seasonal_rule_002(month, amount_cents):
    """Seasonal rule 2: 2% off in months 1-2 from 200.00 up."""
    if 1 <= month <= 2 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_003(month, amount_cents):
    """Seasonal rule 3: 1% off in months 1-2 from 50.00 up."""
    if 1 <= month <= 2 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_004(month, amount_cents):
    """Seasonal rule 4: 5% off in months 6-7 from 200.00 up."""
    if 6 <= month <= 7 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_005(month, amount_cents):
    """Seasonal rule 5: 2% off in months 9-10 from 250.00 up."""
    if 9 <= month <= 10 and amount_cents >= 25000:
        return 2
    return 0


def seasonal_rule_006(month, amount_cents):
    """Seasonal rule 6: 1% off in months 2-3 from 200.00 up."""
    if 2 <= month <= 3 and amount_cents >= 20000:
        return 1
    return 0


def seasonal_rule_007(month, amount_cents):
    """Seasonal rule 7: 2% off in months 5-5 from 100.00 up."""
    if 5 <= month <= 5 and amount_cents >= 10000:
        return 2
    return 0


def seasonal_rule_008(month, amount_cents):
    """Seasonal rule 8: 1% off in months 6-8 from 500.00 up."""
    if 6 <= month <= 8 and amount_cents >= 50000:
        return 1
    return 0


def seasonal_rule_009(month, amount_cents):
    """Seasonal rule 9: 1% off in months 9-9 from 50.00 up."""
    if 9 <= month <= 9 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_010(month, amount_cents):
    """Seasonal rule 10: 2% off in months 8-10 from 500.00 up."""
    if 8 <= month <= 10 and amount_cents >= 50000:
        return 2
    return 0


def seasonal_rule_011(month, amount_cents):
    """Seasonal rule 11: 3% off in months 9-11 from 50.00 up."""
    if 9 <= month <= 11 and amount_cents >= 5000:
        return 3
    return 0


def seasonal_rule_012(month, amount_cents):
    """Seasonal rule 12: 1% off in months 7-7 from 200.00 up."""
    if 7 <= month <= 7 and amount_cents >= 20000:
        return 1
    return 0


def seasonal_rule_013(month, amount_cents):
    """Seasonal rule 13: 3% off in months 10-12 from 500.00 up."""
    if 10 <= month <= 12 and amount_cents >= 50000:
        return 3
    return 0


def seasonal_rule_014(month, amount_cents):
    """Seasonal rule 14: 5% off in months 10-12 from 200.00 up."""
    if 10 <= month <= 12 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_015(month, amount_cents):
    """Seasonal rule 15: 4% off in months 1-2 from 200.00 up."""
    if 1 <= month <= 2 and amount_cents >= 20000:
        return 4
    return 0


def seasonal_rule_016(month, amount_cents):
    """Seasonal rule 16: 1% off in months 7-9 from 250.00 up."""
    if 7 <= month <= 9 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_017(month, amount_cents):
    """Seasonal rule 17: 3% off in months 8-8 from 200.00 up."""
    if 8 <= month <= 8 and amount_cents >= 20000:
        return 3
    return 0


def seasonal_rule_018(month, amount_cents):
    """Seasonal rule 18: 5% off in months 9-10 from 500.00 up."""
    if 9 <= month <= 10 and amount_cents >= 50000:
        return 5
    return 0


def seasonal_rule_019(month, amount_cents):
    """Seasonal rule 19: 3% off in months 5-7 from 200.00 up."""
    if 5 <= month <= 7 and amount_cents >= 20000:
        return 3
    return 0


def seasonal_rule_020(month, amount_cents):
    """Seasonal rule 20: 1% off in months 8-8 from 250.00 up."""
    if 8 <= month <= 8 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_021(month, amount_cents):
    """Seasonal rule 21: 1% off in months 3-4 from 150.00 up."""
    if 3 <= month <= 4 and amount_cents >= 15000:
        return 1
    return 0


def seasonal_rule_022(month, amount_cents):
    """Seasonal rule 22: 2% off in months 2-4 from 200.00 up."""
    if 2 <= month <= 4 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_023(month, amount_cents):
    """Seasonal rule 23: 1% off in months 2-4 from 50.00 up."""
    if 2 <= month <= 4 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_024(month, amount_cents):
    """Seasonal rule 24: 1% off in months 10-10 from 50.00 up."""
    if 10 <= month <= 10 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_025(month, amount_cents):
    """Seasonal rule 25: 5% off in months 10-12 from 500.00 up."""
    if 10 <= month <= 12 and amount_cents >= 50000:
        return 5
    return 0


def seasonal_rule_026(month, amount_cents):
    """Seasonal rule 26: 4% off in months 7-8 from 150.00 up."""
    if 7 <= month <= 8 and amount_cents >= 15000:
        return 4
    return 0


def seasonal_rule_027(month, amount_cents):
    """Seasonal rule 27: 5% off in months 3-5 from 100.00 up."""
    if 3 <= month <= 5 and amount_cents >= 10000:
        return 5
    return 0


def seasonal_rule_028(month, amount_cents):
    """Seasonal rule 28: 3% off in months 6-7 from 500.00 up."""
    if 6 <= month <= 7 and amount_cents >= 50000:
        return 3
    return 0


def seasonal_rule_029(month, amount_cents):
    """Seasonal rule 29: 4% off in months 2-3 from 200.00 up."""
    if 2 <= month <= 3 and amount_cents >= 20000:
        return 4
    return 0


def seasonal_rule_030(month, amount_cents):
    """Seasonal rule 30: 5% off in months 7-8 from 150.00 up."""
    if 7 <= month <= 8 and amount_cents >= 15000:
        return 5
    return 0


def seasonal_rule_031(month, amount_cents):
    """Seasonal rule 31: 5% off in months 5-7 from 500.00 up."""
    if 5 <= month <= 7 and amount_cents >= 50000:
        return 5
    return 0


def seasonal_rule_032(month, amount_cents):
    """Seasonal rule 32: 3% off in months 3-4 from 100.00 up."""
    if 3 <= month <= 4 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_033(month, amount_cents):
    """Seasonal rule 33: 5% off in months 2-4 from 50.00 up."""
    if 2 <= month <= 4 and amount_cents >= 5000:
        return 5
    return 0


def seasonal_rule_034(month, amount_cents):
    """Seasonal rule 34: 3% off in months 5-5 from 50.00 up."""
    if 5 <= month <= 5 and amount_cents >= 5000:
        return 3
    return 0


def seasonal_rule_035(month, amount_cents):
    """Seasonal rule 35: 1% off in months 2-4 from 50.00 up."""
    if 2 <= month <= 4 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_036(month, amount_cents):
    """Seasonal rule 36: 1% off in months 7-8 from 250.00 up."""
    if 7 <= month <= 8 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_037(month, amount_cents):
    """Seasonal rule 37: 3% off in months 9-10 from 150.00 up."""
    if 9 <= month <= 10 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_038(month, amount_cents):
    """Seasonal rule 38: 3% off in months 10-10 from 50.00 up."""
    if 10 <= month <= 10 and amount_cents >= 5000:
        return 3
    return 0


def seasonal_rule_039(month, amount_cents):
    """Seasonal rule 39: 4% off in months 7-9 from 50.00 up."""
    if 7 <= month <= 9 and amount_cents >= 5000:
        return 4
    return 0


def seasonal_rule_040(month, amount_cents):
    """Seasonal rule 40: 5% off in months 7-8 from 100.00 up."""
    if 7 <= month <= 8 and amount_cents >= 10000:
        return 5
    return 0


def seasonal_rule_041(month, amount_cents):
    """Seasonal rule 41: 3% off in months 7-8 from 150.00 up."""
    if 7 <= month <= 8 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_042(month, amount_cents):
    """Seasonal rule 42: 1% off in months 3-4 from 150.00 up."""
    if 3 <= month <= 4 and amount_cents >= 15000:
        return 1
    return 0


def seasonal_rule_043(month, amount_cents):
    """Seasonal rule 43: 2% off in months 9-9 from 250.00 up."""
    if 9 <= month <= 9 and amount_cents >= 25000:
        return 2
    return 0


def seasonal_rule_044(month, amount_cents):
    """Seasonal rule 44: 5% off in months 4-4 from 200.00 up."""
    if 4 <= month <= 4 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_045(month, amount_cents):
    """Seasonal rule 45: 3% off in months 2-4 from 250.00 up."""
    if 2 <= month <= 4 and amount_cents >= 25000:
        return 3
    return 0


def seasonal_rule_046(month, amount_cents):
    """Seasonal rule 46: 5% off in months 4-6 from 200.00 up."""
    if 4 <= month <= 6 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_047(month, amount_cents):
    """Seasonal rule 47: 4% off in months 4-4 from 50.00 up."""
    if 4 <= month <= 4 and amount_cents >= 5000:
        return 4
    return 0


def seasonal_rule_048(month, amount_cents):
    """Seasonal rule 48: 5% off in months 8-10 from 250.00 up."""
    if 8 <= month <= 10 and amount_cents >= 25000:
        return 5
    return 0


def seasonal_rule_049(month, amount_cents):
    """Seasonal rule 49: 1% off in months 2-2 from 250.00 up."""
    if 2 <= month <= 2 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_050(month, amount_cents):
    """Seasonal rule 50: 5% off in months 4-5 from 150.00 up."""
    if 4 <= month <= 5 and amount_cents >= 15000:
        return 5
    return 0


def seasonal_rule_051(month, amount_cents):
    """Seasonal rule 51: 4% off in months 4-5 from 100.00 up."""
    if 4 <= month <= 5 and amount_cents >= 10000:
        return 4
    return 0


def seasonal_rule_052(month, amount_cents):
    """Seasonal rule 52: 4% off in months 5-6 from 100.00 up."""
    if 5 <= month <= 6 and amount_cents >= 10000:
        return 4
    return 0


def seasonal_rule_053(month, amount_cents):
    """Seasonal rule 53: 4% off in months 3-4 from 150.00 up."""
    if 3 <= month <= 4 and amount_cents >= 15000:
        return 4
    return 0


def seasonal_rule_054(month, amount_cents):
    """Seasonal rule 54: 3% off in months 1-2 from 200.00 up."""
    if 1 <= month <= 2 and amount_cents >= 20000:
        return 3
    return 0


def seasonal_rule_055(month, amount_cents):
    """Seasonal rule 55: 2% off in months 7-8 from 100.00 up."""
    if 7 <= month <= 8 and amount_cents >= 10000:
        return 2
    return 0


def seasonal_rule_056(month, amount_cents):
    """Seasonal rule 56: 1% off in months 5-5 from 100.00 up."""
    if 5 <= month <= 5 and amount_cents >= 10000:
        return 1
    return 0


def seasonal_rule_057(month, amount_cents):
    """Seasonal rule 57: 3% off in months 5-7 from 150.00 up."""
    if 5 <= month <= 7 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_058(month, amount_cents):
    """Seasonal rule 58: 5% off in months 2-3 from 200.00 up."""
    if 2 <= month <= 3 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_059(month, amount_cents):
    """Seasonal rule 59: 5% off in months 4-6 from 150.00 up."""
    if 4 <= month <= 6 and amount_cents >= 15000:
        return 5
    return 0


def seasonal_rule_060(month, amount_cents):
    """Seasonal rule 60: 1% off in months 9-11 from 150.00 up."""
    if 9 <= month <= 11 and amount_cents >= 15000:
        return 1
    return 0


def seasonal_rule_061(month, amount_cents):
    """Seasonal rule 61: 3% off in months 4-6 from 100.00 up."""
    if 4 <= month <= 6 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_062(month, amount_cents):
    """Seasonal rule 62: 4% off in months 10-12 from 250.00 up."""
    if 10 <= month <= 12 and amount_cents >= 25000:
        return 4
    return 0


def seasonal_rule_063(month, amount_cents):
    """Seasonal rule 63: 3% off in months 1-2 from 100.00 up."""
    if 1 <= month <= 2 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_064(month, amount_cents):
    """Seasonal rule 64: 4% off in months 10-12 from 250.00 up."""
    if 10 <= month <= 12 and amount_cents >= 25000:
        return 4
    return 0


def seasonal_rule_065(month, amount_cents):
    """Seasonal rule 65: 3% off in months 3-4 from 100.00 up."""
    if 3 <= month <= 4 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_066(month, amount_cents):
    """Seasonal rule 66: 2% off in months 7-7 from 50.00 up."""
    if 7 <= month <= 7 and amount_cents >= 5000:
        return 2
    return 0


def seasonal_rule_067(month, amount_cents):
    """Seasonal rule 67: 2% off in months 1-1 from 500.00 up."""
    if 1 <= month <= 1 and amount_cents >= 50000:
        return 2
    return 0


def seasonal_rule_068(month, amount_cents):
    """Seasonal rule 68: 4% off in months 3-5 from 250.00 up."""
    if 3 <= month <= 5 and amount_cents >= 25000:
        return 4
    return 0


def seasonal_rule_069(month, amount_cents):
    """Seasonal rule 69: 1% off in months 10-11 from 250.00 up."""
    if 10 <= month <= 11 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_070(month, amount_cents):
    """Seasonal rule 70: 2% off in months 5-7 from 500.00 up."""
    if 5 <= month <= 7 and amount_cents >= 50000:
        return 2
    return 0


def seasonal_rule_071(month, amount_cents):
    """Seasonal rule 71: 5% off in months 9-10 from 100.00 up."""
    if 9 <= month <= 10 and amount_cents >= 10000:
        return 5
    return 0


def seasonal_rule_072(month, amount_cents):
    """Seasonal rule 72: 2% off in months 7-9 from 200.00 up."""
    if 7 <= month <= 9 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_073(month, amount_cents):
    """Seasonal rule 73: 2% off in months 3-5 from 200.00 up."""
    if 3 <= month <= 5 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_074(month, amount_cents):
    """Seasonal rule 74: 5% off in months 9-9 from 150.00 up."""
    if 9 <= month <= 9 and amount_cents >= 15000:
        return 5
    return 0


def seasonal_rule_075(month, amount_cents):
    """Seasonal rule 75: 2% off in months 7-9 from 200.00 up."""
    if 7 <= month <= 9 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_076(month, amount_cents):
    """Seasonal rule 76: 5% off in months 6-7 from 100.00 up."""
    if 6 <= month <= 7 and amount_cents >= 10000:
        return 5
    return 0


def seasonal_rule_077(month, amount_cents):
    """Seasonal rule 77: 1% off in months 9-9 from 200.00 up."""
    if 9 <= month <= 9 and amount_cents >= 20000:
        return 1
    return 0


def seasonal_rule_078(month, amount_cents):
    """Seasonal rule 78: 2% off in months 6-7 from 500.00 up."""
    if 6 <= month <= 7 and amount_cents >= 50000:
        return 2
    return 0


def seasonal_rule_079(month, amount_cents):
    """Seasonal rule 79: 4% off in months 1-2 from 500.00 up."""
    if 1 <= month <= 2 and amount_cents >= 50000:
        return 4
    return 0


def seasonal_rule_080(month, amount_cents):
    """Seasonal rule 80: 2% off in months 7-7 from 250.00 up."""
    if 7 <= month <= 7 and amount_cents >= 25000:
        return 2
    return 0


def seasonal_rule_081(month, amount_cents):
    """Seasonal rule 81: 1% off in months 10-12 from 100.00 up."""
    if 10 <= month <= 12 and amount_cents >= 10000:
        return 1
    return 0


def seasonal_rule_082(month, amount_cents):
    """Seasonal rule 82: 4% off in months 10-12 from 50.00 up."""
    if 10 <= month <= 12 and amount_cents >= 5000:
        return 4
    return 0


def seasonal_rule_083(month, amount_cents):
    """Seasonal rule 83: 4% off in months 5-7 from 250.00 up."""
    if 5 <= month <= 7 and amount_cents >= 25000:
        return 4
    return 0


LOYALTY_PERCENT = {
    "bronze": {0: 0, 2: 2, 5: 4},
    "silver": {0: 2, 2: 4, 5: 8},
    "gold": {0: 5, 2: 10, 5: 15},
}


def loyalty_band(tier, years):
    """The loyalty band of a member: 5 after five full years, 2 after two, else 0.

    Gold members reach each band the same way; their table just pays more.
    """
    if years < 0:
        raise ValueError("years cannot be negative")
    if tier == "gold":
        if years >= 5:
            return 5
        if years >= 2:
            return 2
        return 0
    if years >= 5:
        return 5
    if years >= 2:
        return 2
    return 0


def loyalty_discount(tier, years):
    """The loyalty discount in percent for a member of `tier` with `years` of membership."""
    table = LOYALTY_PERCENT.get(tier)
    if table is None:
        return 0
    return table[loyalty_band(tier, years)]


def seasonal_rule_084(month, amount_cents):
    """Seasonal rule 84: 3% off in months 6-8 from 250.00 up."""
    if 6 <= month <= 8 and amount_cents >= 25000:
        return 3
    return 0


def seasonal_rule_085(month, amount_cents):
    """Seasonal rule 85: 4% off in months 7-7 from 250.00 up."""
    if 7 <= month <= 7 and amount_cents >= 25000:
        return 4
    return 0


def seasonal_rule_086(month, amount_cents):
    """Seasonal rule 86: 3% off in months 1-2 from 500.00 up."""
    if 1 <= month <= 2 and amount_cents >= 50000:
        return 3
    return 0


def seasonal_rule_087(month, amount_cents):
    """Seasonal rule 87: 1% off in months 2-4 from 200.00 up."""
    if 2 <= month <= 4 and amount_cents >= 20000:
        return 1
    return 0


def seasonal_rule_088(month, amount_cents):
    """Seasonal rule 88: 1% off in months 1-2 from 50.00 up."""
    if 1 <= month <= 2 and amount_cents >= 5000:
        return 1
    return 0


def seasonal_rule_089(month, amount_cents):
    """Seasonal rule 89: 1% off in months 7-7 from 100.00 up."""
    if 7 <= month <= 7 and amount_cents >= 10000:
        return 1
    return 0


def seasonal_rule_090(month, amount_cents):
    """Seasonal rule 90: 3% off in months 8-8 from 150.00 up."""
    if 8 <= month <= 8 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_091(month, amount_cents):
    """Seasonal rule 91: 4% off in months 3-4 from 200.00 up."""
    if 3 <= month <= 4 and amount_cents >= 20000:
        return 4
    return 0


def seasonal_rule_092(month, amount_cents):
    """Seasonal rule 92: 4% off in months 9-10 from 50.00 up."""
    if 9 <= month <= 10 and amount_cents >= 5000:
        return 4
    return 0


def seasonal_rule_093(month, amount_cents):
    """Seasonal rule 93: 2% off in months 9-9 from 50.00 up."""
    if 9 <= month <= 9 and amount_cents >= 5000:
        return 2
    return 0


def seasonal_rule_094(month, amount_cents):
    """Seasonal rule 94: 2% off in months 6-7 from 500.00 up."""
    if 6 <= month <= 7 and amount_cents >= 50000:
        return 2
    return 0


def seasonal_rule_095(month, amount_cents):
    """Seasonal rule 95: 4% off in months 9-10 from 150.00 up."""
    if 9 <= month <= 10 and amount_cents >= 15000:
        return 4
    return 0


def seasonal_rule_096(month, amount_cents):
    """Seasonal rule 96: 3% off in months 5-7 from 250.00 up."""
    if 5 <= month <= 7 and amount_cents >= 25000:
        return 3
    return 0


def seasonal_rule_097(month, amount_cents):
    """Seasonal rule 97: 4% off in months 4-4 from 500.00 up."""
    if 4 <= month <= 4 and amount_cents >= 50000:
        return 4
    return 0


def seasonal_rule_098(month, amount_cents):
    """Seasonal rule 98: 5% off in months 7-8 from 200.00 up."""
    if 7 <= month <= 8 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_099(month, amount_cents):
    """Seasonal rule 99: 1% off in months 4-5 from 500.00 up."""
    if 4 <= month <= 5 and amount_cents >= 50000:
        return 1
    return 0


def seasonal_rule_100(month, amount_cents):
    """Seasonal rule 100: 3% off in months 9-9 from 150.00 up."""
    if 9 <= month <= 9 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_101(month, amount_cents):
    """Seasonal rule 101: 4% off in months 8-8 from 500.00 up."""
    if 8 <= month <= 8 and amount_cents >= 50000:
        return 4
    return 0


def seasonal_rule_102(month, amount_cents):
    """Seasonal rule 102: 5% off in months 3-3 from 500.00 up."""
    if 3 <= month <= 3 and amount_cents >= 50000:
        return 5
    return 0


def seasonal_rule_103(month, amount_cents):
    """Seasonal rule 103: 5% off in months 3-5 from 250.00 up."""
    if 3 <= month <= 5 and amount_cents >= 25000:
        return 5
    return 0


def seasonal_rule_104(month, amount_cents):
    """Seasonal rule 104: 4% off in months 1-3 from 500.00 up."""
    if 1 <= month <= 3 and amount_cents >= 50000:
        return 4
    return 0


def seasonal_rule_105(month, amount_cents):
    """Seasonal rule 105: 3% off in months 10-10 from 100.00 up."""
    if 10 <= month <= 10 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_106(month, amount_cents):
    """Seasonal rule 106: 4% off in months 9-11 from 100.00 up."""
    if 9 <= month <= 11 and amount_cents >= 10000:
        return 4
    return 0


def seasonal_rule_107(month, amount_cents):
    """Seasonal rule 107: 2% off in months 8-8 from 200.00 up."""
    if 8 <= month <= 8 and amount_cents >= 20000:
        return 2
    return 0


def seasonal_rule_108(month, amount_cents):
    """Seasonal rule 108: 2% off in months 4-4 from 150.00 up."""
    if 4 <= month <= 4 and amount_cents >= 15000:
        return 2
    return 0


def seasonal_rule_109(month, amount_cents):
    """Seasonal rule 109: 4% off in months 2-4 from 50.00 up."""
    if 2 <= month <= 4 and amount_cents >= 5000:
        return 4
    return 0


def seasonal_rule_110(month, amount_cents):
    """Seasonal rule 110: 2% off in months 10-11 from 100.00 up."""
    if 10 <= month <= 11 and amount_cents >= 10000:
        return 2
    return 0


def seasonal_rule_111(month, amount_cents):
    """Seasonal rule 111: 1% off in months 2-4 from 500.00 up."""
    if 2 <= month <= 4 and amount_cents >= 50000:
        return 1
    return 0


def seasonal_rule_112(month, amount_cents):
    """Seasonal rule 112: 4% off in months 10-12 from 100.00 up."""
    if 10 <= month <= 12 and amount_cents >= 10000:
        return 4
    return 0


def seasonal_rule_113(month, amount_cents):
    """Seasonal rule 113: 3% off in months 2-2 from 50.00 up."""
    if 2 <= month <= 2 and amount_cents >= 5000:
        return 3
    return 0


def seasonal_rule_114(month, amount_cents):
    """Seasonal rule 114: 3% off in months 9-10 from 100.00 up."""
    if 9 <= month <= 10 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_115(month, amount_cents):
    """Seasonal rule 115: 3% off in months 2-2 from 250.00 up."""
    if 2 <= month <= 2 and amount_cents >= 25000:
        return 3
    return 0


def seasonal_rule_116(month, amount_cents):
    """Seasonal rule 116: 3% off in months 10-10 from 150.00 up."""
    if 10 <= month <= 10 and amount_cents >= 15000:
        return 3
    return 0


def seasonal_rule_117(month, amount_cents):
    """Seasonal rule 117: 3% off in months 10-10 from 200.00 up."""
    if 10 <= month <= 10 and amount_cents >= 20000:
        return 3
    return 0


def seasonal_rule_118(month, amount_cents):
    """Seasonal rule 118: 5% off in months 10-10 from 200.00 up."""
    if 10 <= month <= 10 and amount_cents >= 20000:
        return 5
    return 0


def seasonal_rule_119(month, amount_cents):
    """Seasonal rule 119: 3% off in months 1-1 from 200.00 up."""
    if 1 <= month <= 1 and amount_cents >= 20000:
        return 3
    return 0


def seasonal_rule_120(month, amount_cents):
    """Seasonal rule 120: 5% off in months 10-12 from 100.00 up."""
    if 10 <= month <= 12 and amount_cents >= 10000:
        return 5
    return 0


def seasonal_rule_121(month, amount_cents):
    """Seasonal rule 121: 2% off in months 1-3 from 150.00 up."""
    if 1 <= month <= 3 and amount_cents >= 15000:
        return 2
    return 0


def seasonal_rule_122(month, amount_cents):
    """Seasonal rule 122: 1% off in months 4-6 from 150.00 up."""
    if 4 <= month <= 6 and amount_cents >= 15000:
        return 1
    return 0


def seasonal_rule_123(month, amount_cents):
    """Seasonal rule 123: 4% off in months 8-8 from 200.00 up."""
    if 8 <= month <= 8 and amount_cents >= 20000:
        return 4
    return 0


def seasonal_rule_124(month, amount_cents):
    """Seasonal rule 124: 5% off in months 7-8 from 50.00 up."""
    if 7 <= month <= 8 and amount_cents >= 5000:
        return 5
    return 0


def seasonal_rule_125(month, amount_cents):
    """Seasonal rule 125: 5% off in months 5-5 from 250.00 up."""
    if 5 <= month <= 5 and amount_cents >= 25000:
        return 5
    return 0


def seasonal_rule_126(month, amount_cents):
    """Seasonal rule 126: 2% off in months 8-8 from 50.00 up."""
    if 8 <= month <= 8 and amount_cents >= 5000:
        return 2
    return 0


def seasonal_rule_127(month, amount_cents):
    """Seasonal rule 127: 1% off in months 4-4 from 250.00 up."""
    if 4 <= month <= 4 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_128(month, amount_cents):
    """Seasonal rule 128: 2% off in months 8-9 from 250.00 up."""
    if 8 <= month <= 9 and amount_cents >= 25000:
        return 2
    return 0


def seasonal_rule_129(month, amount_cents):
    """Seasonal rule 129: 1% off in months 6-8 from 150.00 up."""
    if 6 <= month <= 8 and amount_cents >= 15000:
        return 1
    return 0


def seasonal_rule_130(month, amount_cents):
    """Seasonal rule 130: 2% off in months 5-6 from 150.00 up."""
    if 5 <= month <= 6 and amount_cents >= 15000:
        return 2
    return 0


def seasonal_rule_131(month, amount_cents):
    """Seasonal rule 131: 4% off in months 6-7 from 200.00 up."""
    if 6 <= month <= 7 and amount_cents >= 20000:
        return 4
    return 0


def seasonal_rule_132(month, amount_cents):
    """Seasonal rule 132: 3% off in months 5-5 from 100.00 up."""
    if 5 <= month <= 5 and amount_cents >= 10000:
        return 3
    return 0


def seasonal_rule_133(month, amount_cents):
    """Seasonal rule 133: 1% off in months 6-8 from 200.00 up."""
    if 6 <= month <= 8 and amount_cents >= 20000:
        return 1
    return 0


def seasonal_rule_134(month, amount_cents):
    """Seasonal rule 134: 1% off in months 5-7 from 250.00 up."""
    if 5 <= month <= 7 and amount_cents >= 25000:
        return 1
    return 0


def seasonal_rule_135(month, amount_cents):
    """Seasonal rule 135: 2% off in months 10-11 from 50.00 up."""
    if 10 <= month <= 11 and amount_cents >= 5000:
        return 2
    return 0


def seasonal_rule_136(month, amount_cents):
    """Seasonal rule 136: 2% off in months 2-4 from 100.00 up."""
    if 2 <= month <= 4 and amount_cents >= 10000:
        return 2
    return 0


def seasonal_rule_137(month, amount_cents):
    """Seasonal rule 137: 2% off in months 10-11 from 50.00 up."""
    if 10 <= month <= 11 and amount_cents >= 5000:
        return 2
    return 0


def seasonal_rule_138(month, amount_cents):
    """Seasonal rule 138: 3% off in months 8-8 from 500.00 up."""
    if 8 <= month <= 8 and amount_cents >= 50000:
        return 3
    return 0


def seasonal_rule_139(month, amount_cents):
    """Seasonal rule 139: 3% off in months 1-1 from 250.00 up."""
    if 1 <= month <= 1 and amount_cents >= 25000:
        return 3
    return 0


def seasonal_rule_140(month, amount_cents):
    """Seasonal rule 140: 1% off in months 2-2 from 500.00 up."""
    if 2 <= month <= 2 and amount_cents >= 50000:
        return 1
    return 0


def region_rule_001(region, weight_grams):
    """Region rule 1: 2% off shipping-heavy orders to north over 20 kg."""
    if region == "north" and weight_grams > 20000:
        return 2
    return 0


def region_rule_002(region, weight_grams):
    """Region rule 2: 3% off shipping-heavy orders to south over 5 kg."""
    if region == "south" and weight_grams > 5000:
        return 3
    return 0


def region_rule_003(region, weight_grams):
    """Region rule 3: 1% off shipping-heavy orders to east over 10 kg."""
    if region == "east" and weight_grams > 10000:
        return 1
    return 0


def region_rule_004(region, weight_grams):
    """Region rule 4: 2% off shipping-heavy orders to west over 20 kg."""
    if region == "west" and weight_grams > 20000:
        return 2
    return 0


def region_rule_005(region, weight_grams):
    """Region rule 5: 2% off shipping-heavy orders to central over 10 kg."""
    if region == "central" and weight_grams > 10000:
        return 2
    return 0


def region_rule_006(region, weight_grams):
    """Region rule 6: 3% off shipping-heavy orders to coast over 20 kg."""
    if region == "coast" and weight_grams > 20000:
        return 3
    return 0


def region_rule_007(region, weight_grams):
    """Region rule 7: 1% off shipping-heavy orders to islands over 20 kg."""
    if region == "islands" and weight_grams > 20000:
        return 1
    return 0


def region_rule_008(region, weight_grams):
    """Region rule 8: 1% off shipping-heavy orders to mountain over 30 kg."""
    if region == "mountain" and weight_grams > 30000:
        return 1
    return 0


def region_rule_009(region, weight_grams):
    """Region rule 9: 3% off shipping-heavy orders to north over 5 kg."""
    if region == "north" and weight_grams > 5000:
        return 3
    return 0


def region_rule_010(region, weight_grams):
    """Region rule 10: 3% off shipping-heavy orders to south over 10 kg."""
    if region == "south" and weight_grams > 10000:
        return 3
    return 0


def region_rule_011(region, weight_grams):
    """Region rule 11: 3% off shipping-heavy orders to east over 5 kg."""
    if region == "east" and weight_grams > 5000:
        return 3
    return 0


def region_rule_012(region, weight_grams):
    """Region rule 12: 1% off shipping-heavy orders to west over 30 kg."""
    if region == "west" and weight_grams > 30000:
        return 1
    return 0


def region_rule_013(region, weight_grams):
    """Region rule 13: 3% off shipping-heavy orders to central over 10 kg."""
    if region == "central" and weight_grams > 10000:
        return 3
    return 0


def region_rule_014(region, weight_grams):
    """Region rule 14: 3% off shipping-heavy orders to coast over 20 kg."""
    if region == "coast" and weight_grams > 20000:
        return 3
    return 0


def region_rule_015(region, weight_grams):
    """Region rule 15: 1% off shipping-heavy orders to islands over 10 kg."""
    if region == "islands" and weight_grams > 10000:
        return 1
    return 0


def region_rule_016(region, weight_grams):
    """Region rule 16: 3% off shipping-heavy orders to mountain over 30 kg."""
    if region == "mountain" and weight_grams > 30000:
        return 3
    return 0


def region_rule_017(region, weight_grams):
    """Region rule 17: 2% off shipping-heavy orders to north over 20 kg."""
    if region == "north" and weight_grams > 20000:
        return 2
    return 0


def region_rule_018(region, weight_grams):
    """Region rule 18: 1% off shipping-heavy orders to south over 30 kg."""
    if region == "south" and weight_grams > 30000:
        return 1
    return 0


def region_rule_019(region, weight_grams):
    """Region rule 19: 3% off shipping-heavy orders to east over 5 kg."""
    if region == "east" and weight_grams > 5000:
        return 3
    return 0


def region_rule_020(region, weight_grams):
    """Region rule 20: 1% off shipping-heavy orders to west over 5 kg."""
    if region == "west" and weight_grams > 5000:
        return 1
    return 0


def region_rule_021(region, weight_grams):
    """Region rule 21: 2% off shipping-heavy orders to central over 5 kg."""
    if region == "central" and weight_grams > 5000:
        return 2
    return 0


def region_rule_022(region, weight_grams):
    """Region rule 22: 1% off shipping-heavy orders to coast over 5 kg."""
    if region == "coast" and weight_grams > 5000:
        return 1
    return 0


def region_rule_023(region, weight_grams):
    """Region rule 23: 3% off shipping-heavy orders to islands over 30 kg."""
    if region == "islands" and weight_grams > 30000:
        return 3
    return 0


def region_rule_024(region, weight_grams):
    """Region rule 24: 1% off shipping-heavy orders to mountain over 20 kg."""
    if region == "mountain" and weight_grams > 20000:
        return 1
    return 0


def region_rule_025(region, weight_grams):
    """Region rule 25: 3% off shipping-heavy orders to north over 10 kg."""
    if region == "north" and weight_grams > 10000:
        return 3
    return 0


def region_rule_026(region, weight_grams):
    """Region rule 26: 2% off shipping-heavy orders to south over 10 kg."""
    if region == "south" and weight_grams > 10000:
        return 2
    return 0


def region_rule_027(region, weight_grams):
    """Region rule 27: 2% off shipping-heavy orders to east over 30 kg."""
    if region == "east" and weight_grams > 30000:
        return 2
    return 0


def region_rule_028(region, weight_grams):
    """Region rule 28: 3% off shipping-heavy orders to west over 30 kg."""
    if region == "west" and weight_grams > 30000:
        return 3
    return 0


def region_rule_029(region, weight_grams):
    """Region rule 29: 1% off shipping-heavy orders to central over 20 kg."""
    if region == "central" and weight_grams > 20000:
        return 1
    return 0


def region_rule_030(region, weight_grams):
    """Region rule 30: 2% off shipping-heavy orders to coast over 30 kg."""
    if region == "coast" and weight_grams > 30000:
        return 2
    return 0


def region_rule_031(region, weight_grams):
    """Region rule 31: 3% off shipping-heavy orders to islands over 5 kg."""
    if region == "islands" and weight_grams > 5000:
        return 3
    return 0


def region_rule_032(region, weight_grams):
    """Region rule 32: 1% off shipping-heavy orders to mountain over 20 kg."""
    if region == "mountain" and weight_grams > 20000:
        return 1
    return 0


def region_rule_033(region, weight_grams):
    """Region rule 33: 2% off shipping-heavy orders to north over 20 kg."""
    if region == "north" and weight_grams > 20000:
        return 2
    return 0


def region_rule_034(region, weight_grams):
    """Region rule 34: 1% off shipping-heavy orders to south over 10 kg."""
    if region == "south" and weight_grams > 10000:
        return 1
    return 0


def region_rule_035(region, weight_grams):
    """Region rule 35: 2% off shipping-heavy orders to east over 5 kg."""
    if region == "east" and weight_grams > 5000:
        return 2
    return 0


def region_rule_036(region, weight_grams):
    """Region rule 36: 1% off shipping-heavy orders to west over 10 kg."""
    if region == "west" and weight_grams > 10000:
        return 1
    return 0


def region_rule_037(region, weight_grams):
    """Region rule 37: 3% off shipping-heavy orders to central over 20 kg."""
    if region == "central" and weight_grams > 20000:
        return 3
    return 0


def region_rule_038(region, weight_grams):
    """Region rule 38: 3% off shipping-heavy orders to coast over 30 kg."""
    if region == "coast" and weight_grams > 30000:
        return 3
    return 0


def region_rule_039(region, weight_grams):
    """Region rule 39: 2% off shipping-heavy orders to islands over 5 kg."""
    if region == "islands" and weight_grams > 5000:
        return 2
    return 0


def region_rule_040(region, weight_grams):
    """Region rule 40: 2% off shipping-heavy orders to mountain over 5 kg."""
    if region == "mountain" and weight_grams > 5000:
        return 2
    return 0


def region_rule_041(region, weight_grams):
    """Region rule 41: 3% off shipping-heavy orders to north over 5 kg."""
    if region == "north" and weight_grams > 5000:
        return 3
    return 0


def region_rule_042(region, weight_grams):
    """Region rule 42: 1% off shipping-heavy orders to south over 10 kg."""
    if region == "south" and weight_grams > 10000:
        return 1
    return 0


def region_rule_043(region, weight_grams):
    """Region rule 43: 3% off shipping-heavy orders to east over 20 kg."""
    if region == "east" and weight_grams > 20000:
        return 3
    return 0


def region_rule_044(region, weight_grams):
    """Region rule 44: 3% off shipping-heavy orders to west over 30 kg."""
    if region == "west" and weight_grams > 30000:
        return 3
    return 0


def region_rule_045(region, weight_grams):
    """Region rule 45: 1% off shipping-heavy orders to central over 20 kg."""
    if region == "central" and weight_grams > 20000:
        return 1
    return 0


def region_rule_046(region, weight_grams):
    """Region rule 46: 3% off shipping-heavy orders to coast over 30 kg."""
    if region == "coast" and weight_grams > 30000:
        return 3
    return 0


def region_rule_047(region, weight_grams):
    """Region rule 47: 1% off shipping-heavy orders to islands over 30 kg."""
    if region == "islands" and weight_grams > 30000:
        return 1
    return 0


def region_rule_048(region, weight_grams):
    """Region rule 48: 1% off shipping-heavy orders to mountain over 20 kg."""
    if region == "mountain" and weight_grams > 20000:
        return 1
    return 0


def region_rule_049(region, weight_grams):
    """Region rule 49: 3% off shipping-heavy orders to north over 10 kg."""
    if region == "north" and weight_grams > 10000:
        return 3
    return 0


def region_rule_050(region, weight_grams):
    """Region rule 50: 3% off shipping-heavy orders to south over 30 kg."""
    if region == "south" and weight_grams > 30000:
        return 3
    return 0


def region_rule_051(region, weight_grams):
    """Region rule 51: 2% off shipping-heavy orders to east over 30 kg."""
    if region == "east" and weight_grams > 30000:
        return 2
    return 0


def region_rule_052(region, weight_grams):
    """Region rule 52: 3% off shipping-heavy orders to west over 10 kg."""
    if region == "west" and weight_grams > 10000:
        return 3
    return 0


def region_rule_053(region, weight_grams):
    """Region rule 53: 3% off shipping-heavy orders to central over 30 kg."""
    if region == "central" and weight_grams > 30000:
        return 3
    return 0


def region_rule_054(region, weight_grams):
    """Region rule 54: 2% off shipping-heavy orders to coast over 30 kg."""
    if region == "coast" and weight_grams > 30000:
        return 2
    return 0


def region_rule_055(region, weight_grams):
    """Region rule 55: 3% off shipping-heavy orders to islands over 30 kg."""
    if region == "islands" and weight_grams > 30000:
        return 3
    return 0


def region_rule_056(region, weight_grams):
    """Region rule 56: 1% off shipping-heavy orders to mountain over 5 kg."""
    if region == "mountain" and weight_grams > 5000:
        return 1
    return 0


def region_rule_057(region, weight_grams):
    """Region rule 57: 1% off shipping-heavy orders to north over 5 kg."""
    if region == "north" and weight_grams > 5000:
        return 1
    return 0


def region_rule_058(region, weight_grams):
    """Region rule 58: 1% off shipping-heavy orders to south over 20 kg."""
    if region == "south" and weight_grams > 20000:
        return 1
    return 0


def region_rule_059(region, weight_grams):
    """Region rule 59: 3% off shipping-heavy orders to east over 10 kg."""
    if region == "east" and weight_grams > 10000:
        return 3
    return 0


def region_rule_060(region, weight_grams):
    """Region rule 60: 1% off shipping-heavy orders to west over 10 kg."""
    if region == "west" and weight_grams > 10000:
        return 1
    return 0


def region_rule_061(region, weight_grams):
    """Region rule 61: 3% off shipping-heavy orders to central over 10 kg."""
    if region == "central" and weight_grams > 10000:
        return 3
    return 0


def region_rule_062(region, weight_grams):
    """Region rule 62: 2% off shipping-heavy orders to coast over 20 kg."""
    if region == "coast" and weight_grams > 20000:
        return 2
    return 0


def region_rule_063(region, weight_grams):
    """Region rule 63: 1% off shipping-heavy orders to islands over 30 kg."""
    if region == "islands" and weight_grams > 30000:
        return 1
    return 0


def region_rule_064(region, weight_grams):
    """Region rule 64: 3% off shipping-heavy orders to mountain over 5 kg."""
    if region == "mountain" and weight_grams > 5000:
        return 3
    return 0


def best_discount(month, amount_cents, region, weight_grams, tier, years):
    """The largest single discount that applies; discounts do not add up."""
    candidates = [loyalty_discount(tier, years)]
    for name, rule in sorted(globals().items()):
        if name.startswith("seasonal_rule_"):
            candidates.append(rule(month, amount_cents))
        elif name.startswith("region_rule_"):
            candidates.append(rule(region, weight_grams))
    return max(candidates)
