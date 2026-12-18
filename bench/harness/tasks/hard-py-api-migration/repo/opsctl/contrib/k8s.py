"""Kubernetes commands, as a plugin: list opsctl.contrib.k8s in opsctl.ini's [plugins]."""

PODS = {
    "api-7c9d-1": "Running",
    "api-7c9d-2": "Running",
    "worker-55f1-1": "CrashLoopBackOff",
    "search-0": "Running",
}


def pods(ctx, args):
    """List the pods and their phase."""
    for name in sorted(PODS):
        ctx.say(f"{name:<16} {PODS[name]}")


def pod_logs(ctx, args):
    """Show the log of a pod."""
    if not args or args[0] not in PODS:
        ctx.warn("name a pod")
        return 2
    ctx.say(f"{args[0]}: (no log lines in the last hour)")
    return 0


COMMANDS = {
    "k8s-pods": pods,
    "k8s-logs": pod_logs,
}
