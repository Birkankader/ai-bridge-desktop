"""Plugins: modules that bring their own commands.

A plugin is a module with a COMMANDS mapping {name: handler}. The modules listed in the [plugins]
section of opsctl.ini are installed when the command line starts:

    [plugins]
    modules = opsctl.contrib.k8s
"""

import importlib

from . import registry

_installed = set()


def install(module, *, target=None):
    """Register the commands of a plugin module and return their names.

    target: what provides the `register` function to register them with; the registry module
    unless a test passes a stand-in. Installing a module a second time does nothing."""
    if module.__name__ in _installed:
        return []
    add = getattr(target or registry, "register")
    added = []
    for name, handler in module.COMMANDS.items():
        add(handler, name=name)
        added.append(name)
    _installed.add(module.__name__)
    return added


def load(module_names):
    """Import and install the plugin modules named; returns the names of the commands added."""
    added = []
    for module_name in module_names:
        added += install(importlib.import_module(module_name))
    return added


def installed():
    """The names of the plugin modules installed so far, sorted."""
    return sorted(_installed)
