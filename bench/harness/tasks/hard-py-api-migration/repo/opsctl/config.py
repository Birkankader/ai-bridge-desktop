"""opsctl.ini: the environment to work on, the plugins to load, the old command names.

    [opsctl]
    environment = staging

    [plugins]
    modules = opsctl.contrib.k8s

    [compat]
    legacy_names = yes

Every section and key is optional. The file is read from the current folder unless --config names
another.
"""

import configparser
import pathlib

DEFAULT_FILE = "opsctl.ini"


class Config:
    """The settings of an opsctl.ini, with their defaults."""

    def __init__(self, environment="staging", plugins=(), legacy_names=False):
        self.environment = environment
        self.plugins = tuple(plugins)
        self.legacy_names = legacy_names

    @classmethod
    def read(cls, path=None):
        """The Config of a file; the defaults when the file does not exist and no path was given."""
        explicit = path is not None
        path = pathlib.Path(path if explicit else DEFAULT_FILE)
        if not path.is_file():
            if explicit:
                raise FileNotFoundError(f"no configuration file {path}")
            return cls()
        parser = configparser.ConfigParser()
        parser.read(path, encoding="utf-8")
        modules = parser.get("plugins", "modules", fallback="")
        return cls(
            environment=parser.get("opsctl", "environment", fallback="staging"),
            plugins=[name.strip() for name in modules.replace(",", " ").split() if name.strip()],
            legacy_names=parser.getboolean("compat", "legacy_names", fallback=False),
        )
