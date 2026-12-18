"""Contact cards."""

import re


def contact_card(name, email):
    email = email.strip()
    valid = re.fullmatch(
        r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}",
        email,
    ) is not None
    return {"name": name, "email": email if valid else None, "reachable": valid}
