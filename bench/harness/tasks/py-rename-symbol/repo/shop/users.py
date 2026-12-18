"""User lookups."""

_USERS = {1: "Ada", 2: "Linus", 3: "Grace"}


def get_user_name(user_id):
    """The display name of one user, or "unknown"."""
    return _USERS.get(user_id, "unknown")


def get_user_names(user_ids):
    """The display names of several users, in the same order."""
    return [get_user_name(user_id) for user_id in user_ids]


def get_user_name_length(user_id):
    """How many characters the user's display name has."""
    return len(get_user_name(user_id))
