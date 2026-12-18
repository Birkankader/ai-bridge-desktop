"""Account sign-up."""

from validation import is_valid_email


class SignupError(ValueError):
    pass


def create_account(email, password):
    email = email.strip()
    if not is_valid_email(email):
        raise SignupError(f"invalid email: {email}")
    if len(password) < 8:
        raise SignupError("password too short")
    return {"email": email.lower(), "active": True}
