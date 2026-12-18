"""Customer workflows."""

from db.customers import CustomerRepo

_repo = CustomerRepo()


def forget(customer_id):
    """GDPR erasure of a customer."""
    _repo.remove([customer_id])
