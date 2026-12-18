"""Contact cards."""

import validation


def contact_card(name, email):
    email = email.strip()
    valid = validation.is_valid_email(email)
    return {"name": name, "email": email if valid else None, "reachable": valid}
