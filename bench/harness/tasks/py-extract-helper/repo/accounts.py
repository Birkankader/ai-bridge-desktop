"""Account sign-up."""

import re


class SignupError(ValueError):
    pass


def create_account(email, password):
    email = email.strip()
    if not re.fullmatch(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}", email):
        raise SignupError(f"invalid email: {email}")
    if len(password) < 8:
        raise SignupError("password too short")
    return {"email": email.lower(), "active": True}
