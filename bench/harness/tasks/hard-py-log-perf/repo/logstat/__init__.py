"""logstat: the nightly traffic report of the shop's access log.

events (parsing) -> sessions (sessionize) -> pages, users, concurrency (the figures) -> report.
The rules every figure follows are in the README and in each module's docstrings.
"""

__version__ = "1.6.2"
