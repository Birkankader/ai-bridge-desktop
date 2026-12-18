"""Customer rows."""

from db.base import Repo


class CustomerRepo(Repo):
    table = "customers"
