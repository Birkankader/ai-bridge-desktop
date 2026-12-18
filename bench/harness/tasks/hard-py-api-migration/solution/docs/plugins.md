# Plugins

A plugin is a Python module with a `COMMANDS` mapping from names to handlers. opsctl installs the
modules listed in the `[plugins]` section of `opsctl.ini` when it starts:

```ini
[plugins]
modules = opsctl.contrib.k8s, acme_ops.billing
```

```python
# acme_ops/billing.py
def invoices(ctx, args):
    """List this month's invoices."""


COMMANDS = {"invoices": invoices}
```

`plugins.install(module)` registers each entry of `COMMANDS` with the registry's `register`, as
if the plugin had called `register(handler, name=name)` itself.

## Registering from the plugin's own code

A plugin can also register its commands when it is imported, with the registry directly. Import
`register` under another name if the plugin has a `register` of its own:

```python
from opsctl.registry import register as add_command


def nodes(ctx, args):
    """List the cluster's nodes."""


add_command(nodes, name="k8s-nodes")
```

`examples/hello_plugin.py` is a complete example that runs on its own:

    python -m examples.hello_plugin hello Ada
