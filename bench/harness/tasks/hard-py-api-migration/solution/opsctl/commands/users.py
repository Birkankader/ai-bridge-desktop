"""User administration: user-add, user-remove and the lists of each role."""

from ..registry import register
from .inventory import USERS

ROLES = ("admin", "viewer")


class UserCommands:
    """The user commands, working on one user directory ({login: role})."""

    def __init__(self, directory):
        self.directory = directory

    def add(self, ctx, args):
        """Add a user: user-add LOGIN [ROLE] (viewer without a role)."""
        if not args:
            ctx.warn("name the login to add")
            return 2
        login, role = args[0], (args[1] if len(args) > 1 else "viewer")
        if role not in ROLES:
            ctx.warn(f"unknown role {role}")
            return 2
        if login in self.directory:
            ctx.warn(f"{login} exists already")
            return 1
        if ctx.act(f"add {login} as {role}"):
            self.directory[login] = role
        return 0

    def remove(self, ctx, args):
        """Remove a user: user-remove LOGIN."""
        if not args or args[0] not in self.directory:
            ctx.warn("name a login that exists")
            return 2
        if ctx.act(f"remove {args[0]}"):
            del self.directory[args[0]]
        return 0

    def _lister(self, role):
        def list_role(ctx, args):
            """List the users of one role."""
            for login in sorted(self.directory):
                if self.directory[login] == role:
                    ctx.say(login)

        return list_role

    def install(self):
        """Register the commands of this directory."""
        register(self.add, name="user-add")
        register(self.remove, name="user-remove")
        for role in ROLES:
            register(self._lister(role), name=f"user-list-{role}s")


USER_COMMANDS = UserCommands(dict(USERS))
USER_COMMANDS.install()
