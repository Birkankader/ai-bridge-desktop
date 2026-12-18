"""What a handler gets besides its arguments: where to write, the configuration, the flags."""

import sys

from .config import Config


class Context:
    """The context of one command run.

    out, err: the streams to write to (stdout and stderr unless a test passes others);
    config: the Config of opsctl.ini;
    dry_run: --dry-run was given; handlers that change something only say what they would do;
    verbose: --verbose was given;
    command: the name the command was run by.
    """

    def __init__(self, out=None, err=None, config=None, dry_run=False, verbose=False, command=None):
        self.out = out if out is not None else sys.stdout
        self.err = err if err is not None else sys.stderr
        self.config = config if config is not None else Config()
        self.dry_run = dry_run
        self.verbose = verbose
        self.command = command

    def say(self, text=""):
        """Write a line to out."""
        self.out.write(f"{text}\n")

    def warn(self, text):
        """Write a warning line to err."""
        self.err.write(f"warning: {text}\n")

    def act(self, description):
        """Say what is being done, or with --dry-run what would be done; returns whether to do it."""
        if self.dry_run:
            self.say(f"would {description}")
            return False
        self.say(description[:1].upper() + description[1:])
        return True
