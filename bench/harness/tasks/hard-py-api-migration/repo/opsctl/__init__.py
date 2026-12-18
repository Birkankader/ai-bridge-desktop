"""opsctl: the operations command line of the platform team.

`python -m opsctl COMMAND [ARGS...]` runs a command. The commands live in opsctl/commands/ and
register themselves in the registry (registry.py) when that package is imported; plugins listed in
opsctl.ini add more (plugins.py).
"""

__version__ = "3.8.0"
