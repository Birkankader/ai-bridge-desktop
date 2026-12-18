"""Network checks: dns, port-check and tls_expiry."""

from datetime import date

from ..registry import register
from .inventory import CERTIFICATES, HOSTS, SERVICES


def dns_lookup(ctx, args):
    """Show the address of a host name."""
    if not args:
        ctx.warn("name a host")
        return 2
    address = HOSTS.get(args[0])
    ctx.say(f"{args[0]}: {address or 'not found'}")
    return 0 if address else 1


def check_port(ctx, args):
    """Say which port each service listens on."""
    for name in sorted(SERVICES):
        port = SERVICES[name]["port"]
        ctx.say(f"{name:<10} {port if port else '-'}")


def tls_expiry(ctx, args):
    """List the certificates that expire within N days (30 without an argument), as of a date."""
    days = int(args[0]) if args else 30
    today = date.fromisoformat(args[1]) if len(args) > 1 else date(2026, 12, 17)
    soon = [(host, expires) for host, expires in sorted(CERTIFICATES.items())
            if (date.fromisoformat(expires) - today).days <= days]
    for host, expires in soon:
        ctx.say(f"{host} expires {expires}")
    return 1 if soon else 0


register("dns", dns_lookup)
register("port-check", check_port)
register("tls_expiry", tls_expiry)
