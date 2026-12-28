from datetime import date, timedelta

import pytest

from billing import dunning

TODAY = date(2026, 3, 31)


def invoice(days_late, open_cents=1000, disputed=False):
    return {"number": "R-1", "due": TODAY - timedelta(days=days_late), "open_cents": open_cents, "disputed": disputed}


@pytest.mark.parametrize(
    "days, level, fee",
    [(0, None, 0), (2, None, 0), (3, "first", 0), (13, "first", 0), (14, "second", 500),
     (29, "second", 500), (30, "final", 1500), (400, "final", 1500)],
)
def test_levels_and_fees(days, level, fee):
    expected = [("R-1", level)] if level else []
    assert dunning.reminders([invoice(days)], TODAY) == expected
    assert dunning.fee_cents(invoice(days), TODAY) == fee


def test_paid_and_disputed_invoices_are_left_alone():
    for left_alone in (invoice(60, open_cents=0), invoice(60, disputed=True)):
        assert dunning.reminders([left_alone], TODAY) == []
        assert dunning.fee_cents(left_alone, TODAY) == 0
