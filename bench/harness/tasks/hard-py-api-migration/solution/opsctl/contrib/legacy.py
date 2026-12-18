"""The command names of opsctl 1.x, for old scripts. Loaded when opsctl.ini says:

    [compat]
    legacy_names = yes
"""

from .. import commands  # noqa: F401  (the commands the old names stand for)
from ..commands.status import status
from ..registry import alias, register, register_many
from ..commands.cache import clear_cache, cache_stats

register(status, name="st")
alias("stat", "status")
alias("tail", "logs")
register_many([("flush", clear_cache), ("hitrate", cache_stats)])
