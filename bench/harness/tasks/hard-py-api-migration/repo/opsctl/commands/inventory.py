"""The platform as the commands see it: services, hosts, releases. A fixed picture of staging,
until the commands talk to the real inventory service."""

SERVICES = {
    "api": {"state": "up", "replicas": 4, "port": 8080, "log": ["GET /health 200", "POST /orders 201", "GET /orders/7 404"]},
    "worker": {"state": "up", "replicas": 6, "port": None, "log": ["job 812 done", "job 813 retry", "job 813 done"]},
    "scheduler": {"state": "up", "replicas": 1, "port": None, "log": ["tick", "queued nightly-report", "tick"]},
    "search": {"state": "degraded", "replicas": 2, "port": 9200, "log": ["shard 3 relocating", "slow query 2.4 s"]},
}

HOSTS = {
    "db1.staging.internal": "10.20.0.11",
    "db2.staging.internal": "10.20.0.12",
    "api.staging.internal": "10.20.1.5",
    "search.staging.internal": "10.20.2.9",
}

CERTIFICATES = {
    "api.example.com": "2027-02-01",
    "status.example.com": "2026-12-30",
    "admin.example.com": "2027-06-15",
}

RELEASES = ["2026.11.2", "2026.12.0", "2026.12.1"]

USERS = {
    "ada": "admin",
    "grace": "admin",
    "linus": "viewer",
    "margaret": "viewer",
}


def service(name):
    """The record of a service, or None."""
    return SERVICES.get(name)
